"""Measure actual X11 reader windows. Emit one JSON record per attempted sample."""
import argparse
from collections import Counter
from itertools import cycle
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from time import monotonic, sleep

import psutil
from PIL import Image, ImageChops
from Xlib import X, XK, display, error
from Xlib.ext import xtest

import desktop


RELOAD_QUERY = "渡口的最后一盏灯还亮着"
CHINESE_QUERIES = ("的", "说道", "李清风", "哈哈", RELOAD_QUERY)
SEARCH_QUERIES = {"sparse": "x", "dense": "a", "repeated": "aa", **{q: q for q in CHINESE_QUERIES}}


def chinese_body(newline):
    opening = f"李清风哈哈一笑，说道：“{RELOAD_QUERY}。”"
    paragraphs = (
        "船头的雨越下越大，舱里的孩子已经睡着了。岸边的人收起了伞，望着远处的灯，迟迟没有动身。",
        "“你还记得回去的路吗？”她问。老人点了点头，从怀里掏出一张折了好几道的地图。",
        "风从打开的窗户里钻进来，吹得桌上的纸沙沙作响。角落里有人轻声说道：“等潮水退了再走吧。”",
        "李清风望着水面，忽然想起了故乡的那条小河。每到这个时节，石桥下总能看见成群的鱼儿。",
        "一个背着竹篓的姑娘跑下长堤，鞋底溅起的水花打湿了裙角。\n\n“慢些！”船夫在身后喊道。",
        "他循着声音回头，见那人手里还捧着一只木匣，匣上的铜锁早已生锈，钥匙却像是新配的。",
        "她忍不住哈哈大笑起来，指了指船舷上的刻痕，说道：“原来这就是你说的记号。”",
    )
    end = newline + opening.encode()
    body = bytearray(opening.encode() + newline + b"NO. 7" + newline)
    for paragraph in cycle(paragraphs):
        line = paragraph.encode().replace(b"\n", newline) + newline
        if len(body) + len(line) + len(end) > 9960:
            break
        body.extend(line)
    return bytes(body) + end


def search_body(profile):
    # 每章 12 个 x。高频单字和不重叠的 aa 在两份等长样书里都出现 2140 次。
    group = "aabc" if profile == "repeated" else "a山"
    line = (group * 19 + "灯\n").encode()
    lead = (("xaa" if profile == "repeated" else "xa") + "山" * 18 + "\n").encode().ljust(80, b"\n")
    return (lead + line * 9) * 12 + line * 4


def novel(root, mb, search=False, crlf=False, profile=None, alternate=False, *, chinese=False, bom=False):
    path = root / f"江上夜航-{mb}MB.txt"
    newline = b"\r\n" if crlf else b"\n"
    if chinese:
        body = chinese_body(newline)
    elif profile:
        body = search_body(profile)
    else:
        body = BODY.replace(b"\n", newline)
    if alternate:
        path = root / f"山中清晨-{mb}MB.txt"
        body = body.replace("远山倒映在江面".encode(), "林间晨雾已散去".encode())
    with path.open("wb") as out:
        for chapter in range(1, 100 * mb + 1):
            title = f"第{chapter}章 江上夜航".encode() + newline
            if profile and not chinese:
                title = title[:-1].ljust(39) + newline
            if bom and chapter == 1:
                title = b"\xef\xbb\xbf" + title
            out.write(title)
            text = body + b"moon" if search and chapter == 100 * mb else body
            out.write(text.ljust(10000 - len(title) - len(newline)) + newline)
    if path.stat().st_size != mb * 1_000_000:
        raise ValueError("样书大小不符合预期")
    return path


BODY = "".join(
    f"渡口{i:03}，{line}远山倒映在江面，船头的灯火随风摇曳。\n"
    for i in range(1, 56)
    for line in ("青山沿岸，", "一只小船正缓缓驶来。")
).encode()


def wait_frame(proc, probe, timeout, message, *, interval=0.004):
    deadline = monotonic() + timeout
    while monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"进程提前退出 {proc.returncode}")
        result = probe()
        if result:
            return result
        sleep(interval)
    raise TimeoutError(message)


def reader_window(server):
    for window in server.screen().root.query_tree().children:
        try:
            box = window.get_geometry()
            if box.width >= 700 and box.height >= 420 and window.get_attributes().map_state == X.IsViewable:
                return window
        except (error.BadWindow, error.BadDrawable):
            continue


def body(window, scale=1):
    image = window.get_image(round(390 * scale), round(215 * scale), 480, 340, X.ZPixmap, 0xffffffff)
    return Image.frombytes("RGB", (480, 340), image.data, "raw", "BGRX").convert("L")


def readable(image):
    histogram = image.histogram()
    return sum(histogram[:128]) > 500 and sum(histogram[200:]) > 80000


def resources(proc):
    tree = [proc, *proc.children(recursive=True)]
    rss = cpu = 0
    for child in tree:
        with child.oneshot():
            times = child.cpu_times()
            cpu += times.user + times.system
            rss += child.memory_info().rss
    return {child.pid for child in tree}, cpu, rss


def cpu_sample(proc, seconds):
    pids, before, _ = resources(proc)
    start = monotonic()
    sleep(seconds)
    after_pids, after, rss = resources(proc)
    elapsed = monotonic() - start
    if pids != after_pids:
        raise RuntimeError("CPU 采样期间子进程发生变化")
    return pids, round(100 * (after - before) / elapsed, 2), rss


def press(server, name, modifier=None):
    if modifier:
        mod = server.keysym_to_keycode(XK.string_to_keysym(modifier))
        xtest.fake_input(server, X.KeyPress, mod)
    key = server.keysym_to_keycode(XK.string_to_keysym(name))
    sent = monotonic()
    xtest.fake_input(server, X.KeyPress, key)
    xtest.fake_input(server, X.KeyRelease, key)
    if modifier:
        xtest.fake_input(server, X.KeyRelease, mod)
    server.flush()
    return sent


def highlight_top(window, scale=1):
    # 两版默认纸色下的当前命中均为 #7A5230，采样范围避开侧栏和输入框。
    x, y, width, height = (round(n * scale) for n in (290, 110, 700, 560))
    shot = window.get_image(x, y, width, height, X.ZPixmap, 0xffffffff)
    color = bytes((48, 82, 122))
    if shot.data.count(color) > 125:
        return y + shot.data.find(color) // (width * 4)


def search_once(server, proc, window, query, *, last=False, repeat=False, scale=1):
    for name in ("slash", "BackSpace"):
        sleep(0.04)
        press(server, name)
    if query.isascii():
        for name in query:
            sleep(0.04)
            press(server, name)
    else:
        from gi.repository import Gdk, Gtk

        Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).set_text(query, -1)
        desktop.pump(0.04)
        press(server, "v", "Control_L")
        desktop.pump(0.1)
    sleep(0.04)
    wait_frame(proc, lambda: highlight_top(window, scale) is None, 3, "上一次搜索高亮未消失")
    sent = press(server, "Return")
    first = wait_frame(proc, lambda: highlight_top(window, scale), 5, f"未显示 {query} 的正文高亮")
    if last or repeat:
        if repeat:
            sleep(0.5)
            press(server, "slash")
            sleep(0.1)
            if highlight_top(window, scale) != first:
                raise RuntimeError("再次提交前首项高亮已变化")
            sent = press(server, "Return")
        else:
            press(server, "n", "Shift_L")

        def moved():
            top = highlight_top(window, scale)
            return top is not None and abs(top - first) >= 100

        message = "重复提交没有移至下一处" if repeat else "Shift+N 未从首个命中回绕到末项"
        wait_frame(proc, moved, 5, message)
    return round((monotonic() - sent) * 1000, 1)


def body_changed(previous, current):
    return sum(ImageChops.difference(previous, current).histogram()[64:]) > 500


def body_strip(window):
    return window.get_image(548, 205, 96, 292, X.ZPixmap, 0xffffffff).data


def scroll_once(server, proc, window, letter, modifier=None):
    original = body(window)
    if not readable(original):
        raise RuntimeError("滚动前正文不可见")
    before = body_strip(window)
    sent = press(server, letter, modifier)

    def changed():
        if body_strip(window) == before:
            return None
        observed = monotonic()
        current = body(window)
        if readable(current) and body_changed(original, current):
            return observed

    observed = wait_frame(proc, changed, 3, f"按 {letter} 后正文未滚动", interval=0.0005)
    return round((observed - sent) * 1000, 2)


def scroll_rows(window, region=(355, 205, 288, 390)):
    x, y, width, height = region
    shot = window.get_image(x, y, width, height, X.ZPixmap, 0xffffffff)
    stride = width * 4
    return [shot.data[i:i + stride] for i in range(0, len(shot.data), stride)]


def row_shift(before, after):
    # 空白和重复的扫描线无法确定位置，只统计唯一行。
    counts = Counter(before)
    positions = {row: y for y, row in enumerate(before) if counts[row] == 1}
    shifts = Counter(positions[row] - y for y, row in enumerate(after) if row in positions)
    for shift, votes in shifts.most_common(1):
        if votes >= 8:
            return shift


def round_trip(server, window, proc, unit):
    down, up, modifier, steps = ("j", "k", None, 12) if unit == "line" else ("d", "u", "Control_L", 5)
    region = (320, 120, 610, 530)
    previous = scroll_rows(window, region)
    history = []
    shifts = []
    delays = []
    restored = 0
    for key in down * steps + up * steps:
        delays.append(scroll_once(server, proc, window, key, modifier))
        sleep(0.1)
        current = scroll_rows(window, region)
        shifts.append(row_shift(previous, current))
        if key == down:
            history.append(previous)
        else:
            restored += current == history.pop()
        previous = current
    return dict(round_trip=unit, shifts_px=shifts, restored_steps=restored, scroll_samples_ms=delays)


def auto_scroll(server, window, proc, seconds, ms_per_pixel, scale):
    step_seconds = ms_per_pixel / 1000
    region = tuple(round(n * scale) for n in (355, 205, 288, 390))
    before = scroll_rows(window, region)
    press(server, "F5")
    wait_frame(proc, lambda: scroll_rows(window, region) != before, max(5, 3 * step_seconds), "F5 后正文未滚动")
    pids, cpu, rss = resources(proc)
    rss_samples = [round(rss / 2**20, 2)]
    frame = scroll_rows(window, region)
    # 分数缩放下，Qt 每滚动一个逻辑像素，字形边缘的抗锯齿可能不同。
    stride = scale.as_integer_ratio()[1]
    reference = frame
    grouped = []
    stable = 0
    intervals = []
    shifts = []
    start = last = now = monotonic()
    while now - start < seconds:
        sleep(0.003)
        current = scroll_rows(window, region)
        now = monotonic()
        if now - start >= 60 * len(rss_samples):
            current_pids, _, current_rss = resources(proc)
            if current_pids != pids:
                raise RuntimeError("自动滚动期间进程发生变化")
            rss_samples.append(round(current_rss / 2**20, 2))
        if current != frame:
            intervals.append((now - last) * 1000)
            shift = row_shift(frame, current)
            if shift is not None:
                shifts.append(shift)
                if shift > 0 and frame[shift:] == current[:-shift]:
                    stable += 1
            if stride > 1 and len(intervals) % stride == 0:
                grouped.append(row_shift(reference, current))
                reference = current
            frame, last = current, now
    elapsed = now - start
    after_pids, after_cpu, after_rss = resources(proc)
    press(server, "F5")
    sleep(0.25)
    paused = scroll_rows(window, region)
    sleep(max(0.4, 2 * step_seconds))
    if scroll_rows(window, region) != paused:
        raise RuntimeError("F5 暂停后正文仍在移动")
    if pids != after_pids or not intervals or now - last > max(1, 3 * step_seconds):
        raise RuntimeError("自动滚动中断或进程发生变化")

    intervals.sort()
    return dict(auto_seconds=round(elapsed, 3), frame_changes=len(intervals),
                tracked_frames=len(shifts), stable_frames=stable,
                scroll_px=sum(shifts) if shifts else None,
                grouped_scroll_px=sum(grouped) if grouped and None not in grouped else None,
                max_step_px=max(map(abs, shifts), default=None),
                frame_ms={f"p{p}": round(intervals[math.ceil(len(intervals) * p / 100) - 1], 2)
                          for p in (50, 95, 99)},
                auto_cpu_pct=round(100 * (after_cpu - cpu) / elapsed, 2),
                auto_rss_mib=rss_samples,
                auto_rss_delta_mib=round((after_rss - rss) / 2**20, 2))


def welcome(window, proc, start):
    def toolbar_visible():
        image = window.get_image(60, 20, 580, 55, X.ZPixmap, 0xffffffff)
        band = Image.frombytes("RGB", (580, 55), image.data, "raw", "BGRX")
        histogram = band.convert("L").histogram()
        return sum(histogram[:150]) > 300 and sum(histogram[190:]) > 10000

    wait_frame(proc, toolbar_visible, 10, "未检测到欢迎页工具栏")
    painted = monotonic()
    sleep(0.8)
    pids, _, rss = resources(proc)
    return dict(welcome_ms=round((painted - start) * 1000, 1),
                welcome_mib=round(rss / 2**20, 1), processes=len(pids))


def drop_book(server, window, proc, source, book, previous=None, *, reload=False, scale=1):
    title = server.intern_atom("_NET_WM_NAME")
    if reload:
        expected = proc.io_counters().read_chars + book.stat().st_size
    handle = desktop.start_drag(source, book, 0.2 if previous is None else 0.04)
    try:
        drop = monotonic()
        xtest.fake_input(server, X.ButtonRelease, 1)
        server.flush()

        def painted():
            desktop.pump(0)
            prop = window.get_full_property(title, X.AnyPropertyType)
            ready = not reload or (proc.io_counters().read_chars >= expected and highlight_top(window) is None)
            if ready and prop and prop.value.decode() == book.stem:
                image = body(window, scale)
                if readable(image) and (previous is None or body_changed(previous, image)):
                    return image
            # Some backends deliver the drop only on the next pointer motion.
            if monotonic() - drop < 0.3:
                xtest.fake_input(server, X.MotionNotify, x=590, y=360)
                server.flush()

        frame = wait_frame(proc, painted, 45, f"未检测到《{book.stem}》的书名和新正文")
        return round((monotonic() - drop) * 1000, 1), frame
    finally:
        source.disconnect(handle)


def switch_books(server, window, proc, source, book, frame, count, root):
    alternate = novel(root, book.stat().st_size // 1_000_000, alternate=True)
    delays = []
    sleep(0.5)
    _, cpu, rss = resources(proc)
    for i in range(count):
        target = root / f"切书-{i}.txt"
        target.hardlink_to(alternate if i % 2 == 0 else book)
        delay, frame = drop_book(server, window, proc, source, target, frame)
        delays.append(delay)
    sleep(0.5)
    _, after_cpu, after_rss = resources(proc)
    return dict(switch_samples_ms=delays, switch_cpu_s=round(after_cpu - cpu, 3),
                switch_rss_delta_mib=round((after_rss - rss) / 2**20, 2))


def peak_rss(proc):
    status = Path(f"/proc/{proc.pid}/status").read_text().splitlines()
    peak_kib = next(int(line.split()[1]) for line in status if line.startswith("VmHWM:"))
    return round(peak_kib / 1024, 1)


def read_book(server, window, proc, book, args, home):
    source = desktop.file_source()
    try:
        desktop.pump(0.8)
        open_ms, frame = drop_book(server, window, proc, source, book, scale=args.scale)
        opened = monotonic()
        if args.switches:
            return dict(open_ms=open_ms, **switch_books(server, window, proc, source, book, frame, args.switches, home))
    finally:
        source.destroy()
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    xtest.fake_input(server, X.MotionNotify, x=1220, y=870)
    server.sync()
    if args.reload or args.highlight:
        search_once(server, proc, window, "的" if args.highlight else RELOAD_QUERY, scale=args.scale)
        sleep(0.5)
    if args.reload:
        before = proc.memory_info().rss
        source = desktop.file_source()
        try:
            desktop.pump(0.1)
            reload_ms, _ = drop_book(server, window, proc, source, book, reload=True)
        finally:
            source.destroy()
        sleep(0.5)
        return dict(open_ms=open_ms, reload_ms=reload_ms, before_reload_mib=round(before / 2**20, 1),
                    peak_rss_mib=peak_rss(proc), reload_rss_mib=round(proc.memory_info().rss / 2**20, 1))
    if args.open_only or args.search_profile:
        sleep(0.5)
        return dict(open_ms=open_ms, open_rss_mib=round(proc.memory_info().rss / 2**20, 1),
                    peak_rss_mib=peak_rss(proc))
    # Wait for the chapter notice to close before sampling CPU usage.
    sleep(max(0, opened + 3.3 - monotonic()))
    if args.round_trip:
        return dict(open_ms=open_ms, **round_trip(server, window, proc, args.round_trip))
    if args.auto_scroll_seconds:
        return dict(open_ms=open_ms, ms_per_pixel=args.ms_per_pixel, scale=args.scale,
                    **auto_scroll(server, window, proc, args.auto_scroll_seconds, args.ms_per_pixel, args.scale))
    pids, post_open, _ = cpu_sample(proc, 1)
    sleep(max(0, opened + 6 - monotonic()))
    idle_pids, idle, rss = cpu_sample(proc, 2)
    if pids != idle_pids:
        raise RuntimeError("两次 CPU 采样之间子进程发生变化")
    delays = []
    for i in range(args.scroll_steps):
        if i:
            sleep(0.13)
        delays.append(scroll_once(server, proc, window, "jk"[i % 2]))
    result = dict(
        open_ms=open_ms,
        rss_mib=round(rss / 2**20, 1), processes=len(pids),
        post_open_pct=post_open, idle_pct=idle,
        scroll_ms=delays[0],
    )
    if len(delays) > 1:
        result["scroll_samples_ms"] = delays
    return result


def sample(server, binary, book, args):
    with tempfile.TemporaryDirectory() as home:
        env = dict(os.environ, HOME=home, XDG_CONFIG_HOME=home + "/config",
                   XDG_DATA_HOME=home + "/data", XDG_CACHE_HOME=home + "/cache",
                   XDG_RUNTIME_DIR=home, GTK_A11Y="none", NO_AT_BRIDGE="1",
                   GDK_BACKEND="x11", WINIT_UNIX_BACKEND="x11", QT_QPA_PLATFORM="xcb",
                   XMODIFIERS="@im=none")
        stdin = {"inherit": None, "null": subprocess.DEVNULL, "pipe": subprocess.PIPE}[args.stdin]
        if args.auto_scroll_seconds:
            env.update(QT_SCALE_FACTOR=str(args.scale), SLINT_SCALE_FACTOR=str(args.scale))
            config = Path(env["XDG_CONFIG_HOME"])
            qt = config / "TXTReader/TXTReader.conf"
            rust = config / "txtreader-rust/history.json"
            qt.parent.mkdir(parents=True)
            rust.parent.mkdir(parents=True)
            qt.write_text(f"[General]\nauto_scroll_speed={args.ms_per_pixel}\n")
            rust.write_text(json.dumps(dict(preferences=dict(speed=1000 / args.ms_per_pixel), recent=[])))
        start = monotonic()
        proc = psutil.Popen([binary], env=env, cwd=home, stdin=stdin, stdout=sys.stderr)
        try:
            window = wait_frame(proc, lambda: reader_window(server), 20, "窗口未映射")
            mapped = monotonic()
            if book is None:
                result = welcome(window, proc, start)
            else:
                result = read_book(server, window, proc, book, args, Path(home))
                if args.search_last:
                    query = SEARCH_QUERIES[args.search_last]
                    result.update(search_profile=args.search_last,
                                  last_highlight_ms=search_once(server, proc, window, query, last=True))
                if args.search_repeat:
                    result.update(search_profile=args.search_repeat,
                                  repeat_ms=search_once(server, proc, window, args.search_repeat, repeat=True))
                if args.search_memory:
                    query = SEARCH_QUERIES[args.search_memory]
                    before = proc.memory_info().rss
                    first = search_once(server, proc, window, query)
                    sleep(1)
                    delta = proc.memory_info().rss - before
                    result.update(search_profile=args.search_memory, first_highlight_ms=first,
                                  search_rss_delta_1s_mib=round(delta / 2**20, 2))
                if args.search:
                    result["tail_ms"] = search_once(server, proc, window, "moon")
                    result["common_ms"] = search_once(server, proc, window, "00")
            desktop.close_window(window.id)
            if proc.wait(timeout=10):
                raise RuntimeError(f"退出失败 {proc.returncode}")
            result["map_ms"] = round((mapped - start) * 1000, 1)
            return result
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            if proc.stdin is not None:
                proc.stdin.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", type=Path, nargs="+")
    parser.add_argument("--rounds", type=int, default=5)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--startup-only", action="store_true", help="只测窗口映射、欢迎页工具栏显示及内存")
    mode.add_argument("--sizes", type=int, nargs="+", choices=(1, 10, 50, 100, 128), default=(1, 10, 100))
    parser.add_argument("--reload", action="store_true", help="重新拖入同一份中文样书，核对重读并测量峰值内存")
    parser.add_argument("--highlight", action="store_true", help="搜索「的」后测量自动滚动")
    parser.add_argument("--chinese", action="store_true", help="使用含对白、人物和空行的中文小说样书")
    parser.add_argument("--open-only", action="store_true", help="只测窗口映射、开书和主进程内存")
    parser.add_argument("--bom", action="store_true", help="在样书开头加入 UTF-8 签名，保持文件大小不变")
    parser.add_argument("--crlf", action="store_true", help="使用 CRLF 换行，保持样书字节数不变")
    parser.add_argument("--stdin", choices=("inherit", "null", "pipe"), default="inherit")
    parser.add_argument("--scroll-steps", type=int)
    parser.add_argument("--round-trip", choices=("line", "half"), help="用中文样书测量逐行或半页往返的位移与耗时")
    parser.add_argument("--auto-scroll-seconds", type=int, help="单独测量 F5 滚动期间的正文变化间隔和 CPU 占用")
    parser.add_argument("--scale", type=float, choices=(1, 1.25, 1.5, 1.75, 2), default=1,
                        help="自动滚动时的界面缩放倍数，默认 1")
    parser.add_argument("--ms-per-pixel", type=int, help="自动滚动每逻辑像素的毫秒数，默认 60")
    parser.add_argument("--search", action="store_true", help="滚动后测量书尾词和常见词的首次高亮")
    profile = parser.add_mutually_exclusive_group()
    profile.add_argument("--search-memory", choices=SEARCH_QUERIES,
                         help="在独立进程中测量首次高亮一秒后的常驻内存增量")
    profile.add_argument("--search-last", choices=("dense", "repeated", *CHINESE_QUERIES),
                         help="首项高亮后立即按 Shift+N，测量从提交搜索到末项高亮的时间")
    profile.add_argument("--search-repeat", action="store_const", const="说道",
                         help="再次提交「说道」，测量从按回车到下一处高亮的时间")
    parser.add_argument("--switches", type=int, help="在同一进程交替打开两份不同正文，每次使用新路径")
    args = parser.parse_args()
    args.search_profile = args.search_memory or args.search_last or args.search_repeat
    args.chinese = (args.chinese or args.reload or args.highlight or args.round_trip is not None
                    or args.search_profile in CHINESE_QUERIES)
    if args.round_trip and (args.reload or args.open_only or args.search_profile or
                            args.scroll_steps is not None or args.auto_scroll_seconds is not None):
        parser.error("--round-trip 使用固定的往返滚动序列，只能单独测量")
    if args.reload and (args.open_only or args.search_profile or args.scroll_steps is not None or args.auto_scroll_seconds is not None):
        parser.error("--reload 单独测量同书重载")
    if args.highlight and args.auto_scroll_seconds is None:
        parser.error("--highlight 需要 --auto-scroll-seconds")
    if args.bom and (args.startup_only or args.switches is not None):
        parser.error("--bom 需要单本样书")
    if args.chinese and (args.startup_only or args.search or args.switches is not None or
                         (args.search_profile and args.search_profile not in CHINESE_QUERIES)):
        parser.error("--chinese 适用于开书、滚动和中文查询")
    if args.switches is not None:
        if args.switches < 1:
            parser.error("--switches 必须为正数")
        if (args.startup_only or args.open_only or args.crlf or args.search or args.search_profile
                or args.scroll_steps is not None or args.auto_scroll_seconds is not None):
            parser.error("--switches 使用固定操作序列，只能单独测量")
    if args.auto_scroll_seconds is not None:
        if args.startup_only or args.open_only or args.search or args.search_profile or args.scroll_steps is not None:
            parser.error("--auto-scroll-seconds 只能单独测量")
        if args.ms_per_pixel is None:
            args.ms_per_pixel = 60
        if not 3 <= args.ms_per_pixel <= 2**31 - 1:
            parser.error("自动滚动每像素时间应为不小于 3 的 32 位正整数")
        if args.auto_scroll_seconds * 1000 < 3 * args.ms_per_pixel:
            parser.error("测量时长至少要覆盖三次像素移动")
    elif args.ms_per_pixel is not None or args.scale != 1:
        parser.error("--ms-per-pixel 和 --scale 需要 --auto-scroll-seconds")
    if args.search_profile and (args.startup_only or args.open_only or args.crlf or args.search or args.scroll_steps is not None):
        parser.error("搜索基准使用独立样书和固定操作序列，只能单独测量")
    if args.startup_only and (args.open_only or args.crlf):
        parser.error("--startup-only 不能与 --open-only 或 --crlf 同时使用")
    if (args.startup_only or args.open_only) and (args.search or args.scroll_steps is not None):
        parser.error("单测启动或开书时不能同时测量搜索或滚动")
    if args.scroll_steps is None:
        args.scroll_steps = 1
    elif args.scroll_steps < 1:
        parser.error("--scroll-steps 必须为正数")
    if args.rounds < 1:
        parser.error("--rounds 必须为正数")
    if not os.getenv("TXTREADER_BENCH_DESKTOP"):
        env = dict(os.environ, TXTREADER_BENCH_DESKTOP="1", GDK_BACKEND="x11")
        env.pop("WAYLAND_DISPLAY", None)
        screen = f"{round(1280 * args.scale)}x{round(900 * args.scale)}x24"
        command = [
            "xvfb-run", "-a", "-s", f"-screen 0 {screen} -noreset",
            "dbus-run-session", "--config-file=" + str(Path(__file__).with_name("session.conf").resolve()),
            "--", sys.executable, *sys.argv,
        ]
        # xvfb-run merges stdout and stderr. Keep the JSON stream machine readable.
        with subprocess.Popen(command, env=env, stdout=subprocess.PIPE, text=True, errors="replace") as child:
            for line in child.stdout:
                if line.startswith("SAMPLE "):
                    print(line[7:], end="", flush=True)
                else:
                    sys.stderr.write(line)
            return child.wait()

    failed = 0
    server = display.Display()
    with tempfile.TemporaryDirectory() as root:
        books = {0: None} if args.startup_only else {
            size: novel(Path(root), size, args.search, args.crlf, args.search_profile, chinese=args.chinese, bom=args.bom)
            for size in args.sizes
        }
        for run in range(args.rounds):
            for size, book in books.items():
                for binary in args.binaries:
                    row = dict(binary=binary.name, mb=size, run=run + 1, stdin=args.stdin)
                    if args.chinese:
                        row["chinese"] = True
                    if args.highlight:
                        row["highlight"] = "的"
                    if args.bom:
                        row["bom"] = True
                    if args.crlf:
                        row["crlf"] = True
                    try:
                        row.update(sample(server, binary.resolve(), book, args))
                    except Exception as exc:
                        row["error"] = str(exc)
                        failed += 1
                    print("SAMPLE", json.dumps(row, ensure_ascii=False), flush=True)
            args.binaries.reverse()
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())

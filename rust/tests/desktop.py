"""Run reader regression tests on a private X11 desktop and session bus."""
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def wait_for(test, message):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        value = test()
        if value:
            return value
        time.sleep(0.1)
    raise AssertionError(message)


def window():
    from Xlib import display, error
    result = subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--name", "."],
        capture_output=True, text=True,
    )
    # The private desktop also contains a small tray and a drag source.
    server = display.Display()
    try:
        for wid in result.stdout.splitlines():
            try:
                geometry = server.create_resource_object("window", int(wid)).get_geometry()
            except (error.BadDrawable, error.BadWindow):
                continue
            if geometry.width >= 400 and geometry.height >= 300:
                return wid
    finally:
        server.close()


def wait_for_title(wid, binary, expected):
    # CXX-Qt appends its own suffix in the native window bridge.
    if binary.name == "txtreader-cxx-qt":
        expected += " · CXX-Qt"

    def matches():
        title = subprocess.check_output(["xdotool", "getwindowname", wid], text=True)
        return title.rstrip("\n") == expected

    wait_for(matches, f"窗口标题未更新为「{expected}」")


def close_window(wid):
    from Xlib import X, display, protocol
    server = display.Display()
    target = server.create_resource_object("window", int(wid))
    target.send_event(protocol.event.ClientMessage(
        window=target, client_type=server.intern_atom("WM_PROTOCOLS"),
        data=(32, [server.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0]),
    ))
    server.sync()
    server.close()


def send(*keys):
    subprocess.run(["xdotool", "key", "--delay", "130", *keys], check=True)
    time.sleep(0.35)


def focus_with_held_key(wid):
    # winit synthesizes a key press for keys already held on focus gain.
    from Xlib import X, display
    server = display.Display()
    try:
        server.screen().root.set_input_focus(X.RevertToParent, X.CurrentTime)
        server.sync()
        subprocess.run(["xdotool", "keydown", "m"], check=True)
        try:
            subprocess.run(["xdotool", "windowfocus", "--sync", wid], check=True)
            time.sleep(0.2)
        finally:
            subprocess.run(["xdotool", "keyup", "m"], check=True)
    finally:
        server.close()


def capture():
    from PIL import ImageGrab
    return ImageGrab.grab(xdisplay=os.environ["DISPLAY"]).convert("RGB")


def pixels(image, color):
    return sum(n for n, rgb in image.getcolors(image.width * image.height) if rgb == color)


def find_text(query):
    send("slash")
    subprocess.run(["xdotool", "type", "--delay", "90", query], check=True)
    send("Return")


def visual_check(wid, binary):
    def resize(width, height):
        subprocess.run([
            "xdotool", "windowmove", wid, "0", "0", "windowsize", wid,
            str(width), str(height), "mousemove", "1200", "850",
        ], check=True)
        time.sleep(0.5)

    left = 280
    resize(1080, 720)

    # Locate the paper boundary independently of the native title/toolbar height.
    def paper_bounds(image, x, height):
        rows = [y for y in range(height) if image.getpixel((x, y)) == (250, 248, 239)]
        assert len(rows) > height // 2, "未找到米白阅读区"
        return rows[0], rows[-1] + 1

    def title_visible():
        frame = capture()
        if pixels(frame.crop((left, 0, 760, 250)), (28, 75, 160)) > 500:
            return frame

    image = wait_for(title_visible, "米白纸张未显示蓝色章标题")
    top, bottom = paper_bounds(image, 900, 720)
    body = image.crop((left, 270, 1000, 550))
    assert pixels(body, (34, 34, 34)) > 1000, "正文颜色错误"
    # At 1x scale Qt places the centers of successive short paragraphs 149 px apart.
    # Allow for differences in glyph bounds and rounding between font engines.
    centers = []
    # Match ink only. The toolbar separator and WebView focus outline can
    # cross the first sampling band and are not part of the text.
    def ink_rows(frame, top, bottom, color):
        band = frame.crop((left, top, 980, bottom))
        return [top + y for y in range(band.height)
                if pixels(band.crop((0, y, band.width, y + 1)), color)]

    def measure(rows):
        assert rows and 26 <= rows[-1] - rows[0] + 1 <= 65, rows
        return (rows[0] + rows[-1]) / 2

    centers.append(measure(ink_rows(image, top, 250, (28, 75, 160))))
    for _ in range(2):
        center = round(centers[-1]) + 149
        centers.append(measure(ink_rows(image, center - 60, center + 60, (34, 34, 34))))
    assert all(abs(b - a - 149) <= 6 for a, b in zip(centers, centers[1:])), centers
    if binary.name == "txtreader-iced":
        assert image.crop((300, bottom, 700, 715)).convert("L").getextrema()[0] > 154, "正文覆盖底栏"

    def first_line(frame):
        rows = ink_rows(frame, top, 250, (28, 75, 160))
        assert rows, "滚动时章标题消失"
        return rows[0]

    start = first_line(image)
    send("F5")
    def scrolled():
        frame = capture()
        # Some compositors expose a cleared buffer between two draws.
        if not pixels(frame.crop((left, top, 760, 250)), (28, 75, 160)):
            return False
        return first_line(frame) <= start - 10

    wait_for(scrolled, "正文未向上滚动或章标题消失")
    send("F5")
    paused = first_line(capture())
    time.sleep(0.45)
    assert paused <= start - 9 and first_line(capture()) == paused, "暂停后正文跳动"
    send("ctrl+f")
    assert not pixels(capture().crop((left, top, 760, 250)), (28, 75, 160)), "未翻到下一页"
    send("ctrl+b")
    restored = first_line(capture())
    assert abs(restored - paused) <= 1, f"回翻后首行位置变化 {paused} → {restored}"
    send("g", "g")
    reset = first_line(capture())
    assert abs(reset - start) <= 1, f"回到书首后首行位置变化 {start} → {reset}"

    resize(720, 430)
    find_text("moon")

    def highlighted():
        frame = capture()
        region = frame.crop((left, 135, 693, 376))
        if pixels(region, (49, 106, 197)) > 1000:
            return frame

    image = wait_for(highlighted, "窄窗口中未显示当前搜索高亮")
    send("slash")
    send("ctrl+a", "BackSpace")
    wait_for(lambda: not highlighted(), "清空后高亮仍在")
    subprocess.run(["xdotool", "type", "--delay", "90", "moon"], check=True)
    send("Return")
    wait_for(highlighted, "清空后无法重新搜索")
    if binary.name == "txtreader-iced":
        _, bottom = paper_bounds(image, 640, 430)
        assert image.crop((260, bottom, 320, 425)).convert("L").getextrema()[0] > 154, "搜索后正文覆盖底栏"
    close_window(wid)


def trimmed_check(wid):
    subprocess.run(["xdotool", "windowmove", wid, "0", "0", "windowsize", wid, "1080", "720"], check=True)
    time.sleep(0.5)
    find_text(" moon")
    send("Escape")

    def highlighted():
        body = capture().crop((280, 105, 1060, 650))
        return pixels(body, (49, 106, 197)) > 1000

    assert not highlighted(), "段首空白已被裁去，仍高亮了剩余文字"
    send("n")
    wait_for(highlighted, "未跳转到段落中的完整匹配")
    send("n")
    wait_for(lambda: not highlighted(), "循环查找后仍高亮了不完整的匹配")
    close_window(wid)


def dynamic_check(wid):
    find_text("moon")
    send("Escape")

    def highlighted():
        image = capture()
        if pixels(image, (122, 82, 48)) < 1000:
            return None
        _, paper = max(image.getcolors(image.width * image.height))
        if pixels(image, (0, 0, 0)) < 250:
            return None
        tint = tuple((c * 184 + 127) // 255 + v for c, v in zip(paper, (34, 23, 13)))
        if pixels(image, tint) > 1000:
            return tint

    first = wait_for(highlighted, "动态背景未显示当前匹配和其他匹配的颜色")
    wait_for(lambda: (tint := highlighted()) and tint != first, "渐变后查找颜色未跟随纸色更新")
    close_window(wid)


def fullscreen_search():
    from PIL import ImageChops

    def top_of_page():
        return capture().crop((0, 0, 1220, 270))

    # 聚焦常驻输入框不应另起一行，使正文整体下移。
    def reading_area():
        # Window visibility may precede the first painted glyphs.
        area = capture().crop((400, 180, 1040, 620))
        if pixels(area, (34, 34, 34)) > 1000:
            return area

    normal = wait_for(reading_area, "聚焦前正文未绘制")
    send("slash")
    focused = wait_for(reading_area, "聚焦后正文未绘制")
    send("Escape")
    delta = ImageChops.difference(normal, focused).convert("L")
    assert sum(delta.histogram()[10:]) < 1000, "聚焦搜索框时正文发生移动"

    send("ctrl+p")
    wid = wait_for(window, "全屏后未找到窗口")
    subprocess.run(["xdotool", "windowfocus", wid], check=True)
    time.sleep(0.5)
    page = top_of_page()

    def changed_pixels():
        difference = ImageChops.difference(page, top_of_page()).convert("L")
        return sum(difference.histogram()[10:])

    for key in ("Return", "Escape"):
        send("slash")
        wait_for(lambda: changed_pixels() > 10000, "全屏未显示查找栏")
        send(key)
        wait_for(lambda: changed_pixels() < 1000, f"按 {key} 后未恢复全屏正文")
    send("slash")
    wait_for(lambda: changed_pixels() > 10000, "全屏未显示查找栏")
    send("ctrl+p")
    wid = wait_for(window, "从查找栏退出全屏后未找到窗口")
    subprocess.run(["xdotool", "windowfocus", wid], check=True)
    send("Escape")
    wait_for(lambda: changed_pixels() > 10000, "查找栏拦截了切换全屏的快捷键")
    send("ctrl+p")
    wid = wait_for(window, "重新进入全屏后未找到窗口")
    subprocess.run(["xdotool", "windowfocus", wid], check=True)
    wait_for(lambda: changed_pixels() < 1000, "重新进入全屏后未恢复正文")
    find_text("moon")
    wait_for(lambda: pixels(capture(), (49, 106, 197)) > 1000, "全屏时未显示搜索高亮")
    close_window(wid)


def drop_check(wid, root, history, binary):
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk, Gtk

    source = Gtk.Window()
    source.set_default_size(100, 70)
    source.move(1150, 810)
    source.drag_source_set(Gdk.ModifierType.BUTTON1_MASK, [], Gdk.DragAction.COPY)
    source.drag_source_add_uri_targets()
    source.show_all()

    def pump(seconds):
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            while Gtk.events_pending():
                Gtk.main_iteration_do(False)
            time.sleep(0.01)

    def drag(path):
        path.write_text(f"第1章 测试\n{path.stem}\n" * 4, encoding="utf-8")

        def provide(_, context, data, info, when):
            data.set_uris([path.as_uri()])

        before = current()
        handle = source.connect("drag-data-get", provide)
        source.present()
        pump(0.2)
        for args in (["mousemove", "1195", "850", "mousedown", "1"],
                     ["mousemove", "1170", "826"], ["mousemove", "620", "420"],
                     ["mousemove", "610", "400"]):
            subprocess.run(["xdotool", *args], check=True)
            pump(0.2)
        assert current() == before, "尚未释放鼠标就打开了书籍"
        subprocess.run(["xdotool", "mouseup", "1"], check=True)
        pump(0.2)
        # Floem delivers the pending drop on the next pointer move.
        for x, y in (("600", "390"), ("560", "210"), ("440", "190")):
            subprocess.run(["xdotool", "mousemove", x, y], check=True)
            pump(0.25)
        source.disconnect(handle)

    def current():
        entries = json.loads(history.read_text())["recent"]
        return entries[0]["path"] if entries else ""

    initial = root / "欢迎页.txt"
    drag(initial)
    wait_for(lambda: current() == str(initial), "欢迎页未打开拖入的书籍")
    wait_for_title(wid, binary, initial.stem)
    drag(root / "不支持.txt.md")
    assert current() == str(initial), "错误后缀覆盖了原书"
    book = root / "拖放 50% #新书.TXT"
    drag(book)
    wait_for(lambda: current() == str(book), "拖入本地 TXT 后未打开对应路径")
    wait_for_title(wid, binary, book.stem)
    subprocess.run(["xdotool", "windowfocus", wid], check=True)
    send("ctrl+r", "ctrl+a", "1", "Return")
    wait_for(lambda: json.loads(history.read_text())["recent"][0]["rule"] == "1",
             "第二本书未保存新规则")
    drag(initial)
    wait_for(lambda: current() == str(initial), "再次拖入原书时未打开")
    wait_for_title(wid, binary, initial.stem)
    assert json.loads(history.read_text())["recent"][0]["rule"] == "1", "拖放错误恢复了旧规则"
    source.destroy()
    close_window(wid)


def appearance_portal():
    """Serve only the color-scheme setting on the isolated test bus."""
    import dbus
    import dbus.service
    from dbus.mainloop.glib import DBusGMainLoop
    from gi.repository import GLib
    import threading

    DBusGMainLoop(set_as_default=True)
    name = dbus.service.BusName("org.freedesktop.portal.Desktop", dbus.SessionBus())
    interface = "org.freedesktop.portal.Settings"
    namespace = "org.freedesktop.appearance"

    class Settings(dbus.service.Object):
        scheme = 1

        @dbus.service.method(interface, in_signature="ss", out_signature="v")
        def Read(self, group, key):
            if (group, key) != (namespace, "color-scheme"):
                raise dbus.exceptions.DBusException("unknown setting")
            return dbus.UInt32(self.scheme, variant_level=2)

        @dbus.service.signal(interface, signature="ssv")
        def SettingChanged(self, group, key, value):
            pass

        def change(self, value):
            self.scheme = value
            self.SettingChanged(namespace, "color-scheme", dbus.UInt32(value))

    portal = Settings(name, "/org/freedesktop/portal/desktop")
    threading.Thread(target=GLib.MainLoop().run, daemon=True).start()
    return portal


def check_paper(rgb):
    wait_for(lambda: pixels(capture(), rgb) > 50000, f"阅读背景未更新为 {rgb}")


def run_reader(binary, root, check_tray, scenario):
    sample = root / ("三体.第一部.txt.TXT" if scenario == "title" else "阅读测试.txt")
    gap = "　\t\n\n" * 1024
    text = "".join(
        f"第{n}章 远山\n" + gap + "山色空濛 🌉 moonlight\n" * 80 for n in (1, 2)
    )
    if scenario in ("visual", "fullscreen"):
        text = ("第1章 夜航\n风从河面吹来。\n船尾的灯亮了。\n岸边有人招手。\n"
                "钟声传到对岸。\n渡口只剩一条小船。\n日落后，最后一班船缓缓驶出港口。\n"
                "moon 河上的月光。\n" + "雾散了，远山清晰可见。\n" * 20)
    if scenario == "revision":
        text = "".join(f"第{n}章 江畔\n" + "清晨小路上的风。\n" * 70 for n in range(1, 6))
    if scenario == "trimmed":
        text = "第1章 夜航\n moon 河面上的月光。\n岸边 moon 清风。\n" + "清风拂过水面。\n" * 18
    if scenario == "dynamic":
        text = "第1章 夜航\n" + "moon 河面上的月光。\n" * 9
    if check_tray:
        text = "".join(
            f"第{n}章 远山\n" + "风从河面吹来。\n" * 50 + "moon 河上的月光。\n"
            + "雾散了，远山清晰可见。\n" * 50 for n in (1, 2)
        )
    sample.write_text(text, encoding="utf-8")
    path = root / "txtreader-rust/history.json"
    path.parent.mkdir()
    preferences = {"sidebar": True}
    if scenario == "night":
        portal = appearance_portal()
        preferences["theme"] = "xp"
    if scenario == "dynamic":
        preferences.update(theme="xp", dynamic=True)
    if scenario in ("visual", "fullscreen", "trimmed") or check_tray:
        preferences["theme"] = "xp"
    path.write_text(json.dumps({"preferences": preferences, "recent": []}))

    def bookmarks():
        entries = json.loads(path.read_text())["recent"]
        return entries[0]["bookmarks"] if entries else []

    proc = subprocess.Popen([binary] if scenario in ("welcome", "drop") else [binary, sample])
    try:
        wid = wait_for(window, "没有找到阅读窗口")
        subprocess.run(["xdotool", "windowfocus", wid], check=True)
        time.sleep(1.2)
        if scenario == "night":
            def change(value):
                portal.change(value)
                if binary.name == "txtreader-cxx-qt":
                    # The native Qt bridge has no idle wake-up entry point.
                    time.sleep(0.25)
                    subprocess.run(["xdotool", "windowfocus", wid], check=True)
                    send("Home")

            xp, dark, mac = (250, 248, 239), (30, 30, 30), (248, 249, 251)
            check_paper(dark)
            change(2)
            check_paper(xp)
            # Wait for transient notices and animation timers to stop.
            time.sleep(2)
            change(1)
            check_paper(dark)
            change(0)
            check_paper(xp)
            send("ctrl+t")
            check_paper(mac)
            change(1)
            check_paper(dark)
            close_window(wid)
            assert proc.wait(timeout=6) == 0
            saved = json.loads(path.read_text())["preferences"]
            assert saved["theme"] == "dark" and saved["theme_before_dark"] == "macos", saved
            proc = subprocess.Popen([binary, sample])
            wid = wait_for(window, "夜间重开失败")
            check_paper(dark)
            wait_for_title(wid, binary, sample.stem)
            change(2)
            check_paper(mac)
            close_window(wid)
        elif scenario == "title":
            wait_for_title(wid, binary, "三体.第一部.txt")
            close_window(wid)
        elif scenario == "welcome":
            wait_for_title(wid, binary, "TXT 小说阅读器")
            send("ctrl+r", "ctrl+a")
            subprocess.run(["xdotool", "type", "--delay", "75", "abc"], check=True)
            send("Return")
            close_window(wid)
        elif scenario == "revision":
            send("bracketright", "bracketright")
            send("m")
            expected = text.encode().index("第2章".encode())
            assert wait_for(bookmarks, "第二章未保存书签") == [expected]
            close_window(wid)
            assert proc.wait(timeout=6) == 0
            original = json.loads(path.read_text())["recent"][0]
            sample.write_text(text.replace("清晨", "傍晚", 1), encoding="utf-8")
            proc = subprocess.Popen([binary, sample])
            wid = wait_for(window, "修订后未重新打开")
            def reopened():
                entry = json.loads(path.read_text())["recent"][0]
                return entry if entry["digest"] != original["digest"] else None
            saved = wait_for(reopened, "未载入修订后的文件")
            wait_for_title(wid, binary, sample.stem)
            assert saved["position"] == expected and saved["bookmarks"] == [expected], saved
            if binary.name in ("txtreader-winit", "txtreader-xilem"):
                focus_with_held_key(wid)
                assert bookmarks() == [expected], "切回窗口时误触了书签快捷键"
            else:
                subprocess.run(["xdotool", "windowfocus", wid], check=True)
            send("m")
            wait_for(lambda: not bookmarks(), "正文未恢复到第二章的书签位置")
            close_window(wid)
        elif scenario == "rule":
            wait_for(lambda: json.loads(path.read_text())["recent"], "测试书未打开")
            updated = text + "append 第三章\n新内容\n"
            sample.write_text(updated, encoding="utf-8")
            send("ctrl+r", "ctrl+a")
            subprocess.run(["xdotool", "type", "--delay", "75", "append"], check=True)
            send("Return")

            def reloaded():
                entry = json.loads(path.read_text())["recent"][0]
                return entry["rule"] == "append" and entry["length"] == len(updated.encode())

            wait_for(reloaded, "更改章节规则后未重读追加内容")
            send("ctrl+r", "ctrl+a", "BackSpace", "Return")
            close_window(wid)
        elif scenario == "trimmed":
            trimmed_check(wid)
        elif scenario == "dynamic":
            dynamic_check(wid)
        elif scenario == "fullscreen":
            fullscreen_search()
        elif scenario == "drop":
            drop_check(wid, root, path, binary)
        elif scenario == "visual":
            visual_check(wid, binary)
        elif check_tray:
            wait_for(lambda: json.loads(path.read_text())["recent"], "托盘测试用书未加载")
            wait_for(lambda: pixels(capture(), (34, 34, 34)) > 1000, "正文未绘制")
            find_text("moon")
            send("Escape")
            send("n")
            send("m")
            initial = wait_for(bookmarks, "关闭前未保存书签")
            assert initial[0] > text.encode().index("第2章".encode()), ("关闭前未跳到第二个匹配", initial)
            check_tray(proc, wid, bookmarks)
        else:
            # Opening an empty bookmark list must leave reading shortcuts available.
            send("g", "m")
            send("apostrophe")
            send("j", "j", "j", "j", "bracketleft", "bracketleft")
            send("m")
            initial = wait_for(bookmarks, "书签未写入")
            first_body = text.encode().index("山色".encode())
            assert len(initial) == 1 and initial[0] >= first_body, initial
            send("shift+m")
            send("apostrophe", "ctrl+p")
            send("Delete")
            time.sleep(2.2)
            assert bookmarks() == initial, "全屏切换后旧焦点误删了书签"
            wid = wait_for(window, "全屏后未找到窗口")
            subprocess.run(["xdotool", "windowfocus", wid], check=True)
            send("apostrophe", "Delete")
            wait_for(lambda: not bookmarks(), "全屏时无法删除主动聚焦的书签")
            send("ctrl+p")
            wid = wait_for(window, "退出全屏后未恢复窗口")
            subprocess.run(["xdotool", "windowfocus", wid], check=True)
            send("m")
            wait_for(bookmarks, "退出全屏后无法添加书签")
            send("apostrophe", "Delete")
            wait_for(lambda: not bookmarks(), "选中可见书签时无法删除")
            close_window(wid)
        assert proc.wait(timeout=6) == 0
        if scenario == "rule":
            assert reloaded(), "留空覆盖了已应用的章节规则"
        if scenario == "welcome":
            saved = json.loads(path.read_text())
            assert saved.get("default_rule") == "abc", "欢迎页未保存章节规则"
            assert not saved["recent"], "设置规则时生成了阅读记录"
        print(binary.name, "通过")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=5)


def exercise_tray(proc, wid, bookmarks, activate, release_host, quit_reader):
    if not release_host:
        activate()
        wait_for(lambda: not window(), "点击托盘未隐藏窗口")
        activate()
        wid = wait_for(window, "点击托盘未显示窗口")
    close_window(wid)
    wait_for(lambda: not window(), "关闭后未隐藏")
    assert proc.poll() is None
    if release_host:
        release_host()
        shown = wait_for(window, "托盘服务退出后未恢复隐藏窗口")
    else:
        activate()
        shown = wait_for(window, "点击托盘未恢复窗口")
    subprocess.run(["xdotool", "mousemove", "--window", shown, "400", "400",
                    "windowfocus", shown], check=True)
    time.sleep(1.2)
    wait_for(lambda: pixels(capture(), (34, 34, 34)) > 1000, "托盘恢复后正文未绘制")
    saved = bookmarks()[0]
    send("n")
    send("m")
    wait_for(lambda: len(bookmarks()) == 2 and 0 < bookmarks()[0] < saved,
             "恢复后未从第二个匹配回到第一个匹配")
    send("m")
    wait_for(lambda: bookmarks() == [saved], "恢复后无法撤销新书签")
    send("n")
    time.sleep(0.6)
    send("apostrophe")
    send("Delete")
    wait_for(lambda: not bookmarks(), "恢复后无法删除原书签")
    if release_host:
        close_window(shown)
    else:
        quit_reader()


def xembed_check(stack, root, host_loss):
    # Qt's xcb plugin needs a window manager to map a withdrawn window again.
    config = root / "twmrc"
    config.write_text("RandomPlacement\nNoTitle\nNoGrabServer\nUsePPosition \"on\"\n" + "".join(
        f'{name}Font "fixed"\n' for name in ("Title", "Resize", "Menu", "Icon", "IconManager")
    ))
    wm = stack.enter_context(subprocess.Popen(
        ["twm", "-f", config], env=dict(os.environ, LC_ALL="C"),
    ))
    stack.callback(wm.terminate)
    time.sleep(0.4)
    assert wm.poll() is None, "窗口管理器未启动"
    tray = stack.enter_context(subprocess.Popen([
        "stalonetray", "--config", "/dev/null", "--geometry", "1x1-0+0",
        "--icon-size", "32", "--slot-size", "32", "--window-type", "dock",
    ]))
    stack.callback(tray.terminate)
    wait_for(lambda: subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--name", "stalonetray"],
        capture_output=True,
    ).returncode == 0, "X11 托盘没有启动")

    def click(button):
        subprocess.run(["xdotool", "mousemove", "1264", "16", "click", button], check=True)
        time.sleep(0.5)

    def quit_reader():
        click("3")
        subprocess.run(["xdotool", "mousemove", "1220", "57", "click", "1"], check=True)

    def check(proc, wid, bookmarks):
        exercise_tray(proc, wid, bookmarks, lambda: click("1"),
                      tray.terminate if host_loss else None, quit_reader)

    return check


def tray_check(host_loss):
    # The mock host runs on the private bus. Never register on the user's desktop.
    import dbus
    import dbus.service
    from dbus.mainloop.glib import DBusGMainLoop
    from gi.repository import GLib
    import threading

    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    name = "org.kde.StatusNotifierWatcher"
    registration = dbus.service.BusName(name, bus)

    class Watcher(dbus.service.Object):
        item = None

        @dbus.service.method(name, in_signature="s", out_signature="")
        def RegisterStatusNotifierItem(self, service):
            self.item = str(service)

        @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
        def Get(self, iface, key):
            return dbus.Boolean(key == "IsStatusNotifierHostRegistered")

        @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
        def GetAll(self, iface):
            return {"IsStatusNotifierHostRegistered": dbus.Boolean(True)}

    watcher = Watcher(registration, "/StatusNotifierWatcher")
    loop = GLib.MainLoop()
    threading.Thread(target=loop.run, daemon=True).start()

    def check(proc, wid, bookmarks):
        service = wait_for(lambda: watcher.item, "未注册托盘")
        item = dbus.Interface(bus.get_object(service, "/StatusNotifierItem"), "org.kde.StatusNotifierItem")

        def quit_reader():
            menu = dbus.Interface(bus.get_object(service, "/MenuBar"), "com.canonical.dbusmenu")
            _, layout = menu.GetLayout(0, -1, [])
            quit_id = next(entry[0] for entry in layout[2] if entry[1].get("label") == "退出")
            menu.Event(quit_id, "clicked", dbus.String("", variant_level=1), 0, ignore_reply=True)

        release = (lambda: bus.release_name(name)) if host_loss else None
        exercise_tray(proc, wid, bookmarks, lambda: item.Activate(0, 0), release, quit_reader)

    return check


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--tray", action="store_true")
    mode.add_argument("--tray-loss", action="store_true")
    for scenario in ("visual", "welcome", "rule", "fullscreen", "drop", "dynamic", "trimmed", "revision", "title", "night"):
        mode.add_argument("--" + scenario, dest="scenario", action="store_const", const=scenario)
    args = parser.parse_args()
    if not os.environ.get("TXTREADER_TEST_DESKTOP"):
        env = dict(os.environ, TXTREADER_TEST_DESKTOP="1")
        env.pop("WAYLAND_DISPLAY", None)
        sys.exit(subprocess.call([
            "xvfb-run", "-a", "-s", "-screen 0 1280x900x24", "dbus-run-session",
            "--config-file=" + str(Path(__file__).with_name("session.conf").resolve()),
            "--", sys.executable, *sys.argv,
        ], env=env))
    with tempfile.TemporaryDirectory() as temp, ExitStack() as stack:
        root = Path(temp)
        os.environ.update(
            XDG_CONFIG_HOME=temp, XDG_CACHE_HOME=temp + "/cache", XDG_DATA_HOME=temp + "/data",
            NO_AT_BRIDGE="1", WEBKIT_DISABLE_DMABUF_RENDERER="1", GTK_A11Y="none", GDK_BACKEND="x11", QT_QPA_PLATFORM="xcb", WINIT_UNIX_BACKEND="x11",
            GTK_IM_MODULE="gtk-im-context-simple", XMODIFIERS="@im=none",
        )
        check_tray = None
        if args.tray or args.tray_loss:
            if args.binary.name == "txtreader-cxx-qt":
                check_tray = xembed_check(stack, root, args.tray_loss)
            else:
                check_tray = tray_check(args.tray_loss)
        run_reader(args.binary.resolve(), root, check_tray, args.scenario)

"""Run reader regression tests on a private X11 desktop and session bus."""
import argparse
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
    result = subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--name", "TXTReader"],
        capture_output=True, text=True,
    )
    return next(iter(result.stdout.splitlines()), None)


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


def capture():
    from PIL import ImageGrab
    return ImageGrab.grab(xdisplay=os.environ["DISPLAY"]).convert("RGB")


def pixels(image, color):
    return sum(n for n, rgb in image.getcolors(image.width * image.height) if rgb == color)


def find_moon():
    send("slash")
    subprocess.run(["xdotool", "type", "--delay", "90", "moon"], check=True)
    send("Return")


def visual_check(wid, binary):
    def resize(width, height):
        subprocess.run([
            "xdotool", "windowmove", wid, "0", "0", "windowsize", wid,
            str(width), str(height), "mousemove", "1200", "850",
        ], check=True)
        time.sleep(0.5)

    # libui places the chapter selector above the page. Other readers use a sidebar.
    left = 20 if binary.name == "txtreader-libui" else 280
    resize(1080, 720)

    def title_visible():
        frame = capture()
        if pixels(frame.crop((left, 110, 760, 255)), (28, 75, 160)) > 500:
            return frame

    image = wait_for(title_visible, "米白纸张未显示蓝色章标题")
    body = image.crop((left, 270, 1000, 550))
    assert pixels(body, (34, 34, 34)) > 1000, "正文颜色错误"
    # At 1x scale Qt places the centers of successive short paragraphs 149 px apart.
    # Allow for differences in glyph bounds and rounding between font engines.
    centers = []
    for top, bottom in [(110, 255), (265, 395), (410, 555)]:
        band = image.crop((left, top, 980, bottom)).convert("L")
        bounds = band.point(lambda v: 255 if v < 154 else 0).getbbox()
        assert bounds and 26 <= bounds[3] - bounds[1] <= 65, (top, bounds)
        centers.append(top + (bounds[1] + bounds[3]) / 2)
    assert all(abs(b - a - 149) <= 6 for a, b in zip(centers, centers[1:])), centers
    if binary.name == "txtreader-iced":
        assert image.crop((300, 682, 700, 715)).convert("L").getextrema()[0] > 154, "正文覆盖底栏"

    def first_line(frame):
        band = frame.crop((left, 105, 980, 255)).convert("L")
        bounds = band.point(lambda v: 255 if v < 154 else 0).getbbox()
        assert bounds, "滚动时章标题消失"
        return bounds[1]

    start = first_line(image)
    send("F5")
    wait_for(lambda: first_line(capture()) <= start - 10, "正文未向上滚动")
    send("F5")
    paused = first_line(capture())
    time.sleep(0.45)
    assert paused <= start - 9 and first_line(capture()) == paused, "暂停后正文跳动"
    send("ctrl+f")
    assert not pixels(capture().crop((left, 110, 760, 255)), (28, 75, 160)), "未翻到下一页"
    send("ctrl+b")
    restored = first_line(capture())
    assert abs(restored - paused) <= 1, f"回翻后首行位置变化 {paused} → {restored}"
    send("g", "g")
    reset = first_line(capture())
    assert abs(reset - start) <= 1, f"回到书首后首行位置变化 {start} → {reset}"

    resize(720, 430)
    find_moon()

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
        assert image.crop((260, 390, 320, 425)).convert("L").getextrema()[0] > 154, "搜索后正文覆盖底栏"
    close_window(wid)


def fullscreen_search():
    from PIL import ImageChops

    def top_of_page():
        return capture().crop((0, 0, 1220, 270))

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
    find_moon()
    wait_for(lambda: pixels(capture(), (49, 106, 197)) > 1000, "全屏时未显示搜索高亮")
    close_window(wid)


def run_reader(binary, root, check_tray, scenario):
    sample = root / "阅读测试.txt"
    gap = "　\t\n\n" * 1024
    text = "".join(
        f"第{n}章 远山\n" + gap + "山色空濛 🌉 moonlight\n" * 80 for n in (1, 2)
    )
    if scenario in ("visual", "fullscreen"):
        text = ("第1章 夜航\n风从河面吹来。\n船尾的灯亮了。\n岸边有人招手。\n"
                "钟声传到对岸。\n渡口只剩一条小船。\n日落后，最后一班船缓缓驶出港口。\n"
                "moon 河上的月光。\n" + "雾散了，远山清晰可见。\n" * 20)
    sample.write_text(text, encoding="utf-8")
    path = root / "txtreader-rust/history.json"
    path.parent.mkdir()
    preferences = {"sidebar": True}
    if scenario in ("visual", "fullscreen"):
        preferences["theme"] = "xp"
    path.write_text(json.dumps({"preferences": preferences, "recent": []}))
    proc = subprocess.Popen([binary] if scenario == "welcome" else [binary, sample])
    try:
        wid = wait_for(window, "没有找到阅读窗口")
        subprocess.run(["xdotool", "windowfocus", wid], check=True)
        time.sleep(1.2)
        if scenario == "welcome":
            send("ctrl+r")
            subprocess.run(["xdotool", "type", "--delay", "75", "abc"], check=True)
            send("Return")
            close_window(wid)
        elif scenario == "fullscreen":
            fullscreen_search()
        elif scenario == "visual":
            visual_check(wid, binary)
        elif check_tray:
            check_tray(proc, wid)
        else:
            def bookmarks():
                entries = json.loads(path.read_text())["recent"]
                return entries[0]["bookmarks"] if entries else []

            # Opening an empty bookmark list must leave reading shortcuts available.
            send("apostrophe")
            send("j", "j", "j", "j", "bracketleft", "bracketleft")
            send("m")
            initial = wait_for(bookmarks, "书签未写入")
            first_body = text.encode().index("山色".encode())
            assert len(initial) == 1 and initial[0] >= first_body, initial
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
        if scenario == "welcome":
            saved = json.loads(path.read_text())
            assert saved.get("default_rule") == "abc", "欢迎页未保存章节规则"
            assert not saved["recent"], "设置规则时生成了阅读记录"
        print(binary.name, "通过")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=5)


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

    def check(proc, wid):
        service = wait_for(lambda: watcher.item, "未注册托盘")
        item = dbus.Interface(bus.get_object(service, "/StatusNotifierItem"), "org.kde.StatusNotifierItem")
        close_window(wid)
        wait_for(lambda: not window(), "关闭后未隐藏")
        assert proc.poll() is None
        if host_loss:
            bus.release_name(name)
            shown = wait_for(window, "托盘服务退出后未恢复隐藏窗口")
            close_window(shown)
            return
        item.Activate(0, 0)
        wait_for(window, "点击托盘未恢复窗口")
        menu = dbus.Interface(bus.get_object(service, "/MenuBar"), "com.canonical.dbusmenu")
        _, layout = menu.GetLayout(0, -1, [])
        quit_id = next(entry[0] for entry in layout[2] if entry[1].get("label") == "退出")
        menu.Event(quit_id, "clicked", dbus.String("", variant_level=1), 0)

    return check


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--tray", action="store_true")
    mode.add_argument("--tray-loss", action="store_true")
    for scenario in ("visual", "welcome", "fullscreen"):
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
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        os.environ.update(
            XDG_CONFIG_HOME=temp, XDG_CACHE_HOME=temp + "/cache", XDG_DATA_HOME=temp + "/data",
            NO_AT_BRIDGE="1", WEBKIT_DISABLE_DMABUF_RENDERER="1", GTK_A11Y="none", GDK_BACKEND="x11", QT_QPA_PLATFORM="xcb", WINIT_UNIX_BACKEND="x11",
            GTK_IM_MODULE="gtk-im-context-simple", XMODIFIERS="@im=none",
        )
        check_tray = tray_check(args.tray_loss) if args.tray or args.tray_loss else None
        run_reader(args.binary.resolve(), root, check_tray, args.scenario)

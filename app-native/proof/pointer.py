#!/usr/bin/python3
"""Reuse the N.3 pointer-local targeting method on the production window."""

import json
import re
import time
from session import Session, ROOT

s = Session("pointer")
try:
    s.prepare()
    s.env["WAYLAND_DEBUG"] = "1"
    state = s.profile / "config/player/window.json"
    state.parent.mkdir(parents=True, exist_ok=True)
    state.write_text(
        json.dumps(
            dict(
                width=1280,
                height=800,
                x=None,
                y=None,
                maximised=False,
                sidebar_width=232,
                queue_width=320,
            )
        )
    )
    app = s.start([ROOT / "target/debug/patina-player-native"], "wayland")
    frame = s.find("Patina Player", "frame")
    trace = s.profile / "wayland.log"
    cursor = trace.open()
    cursor.seek(0, 2)

    def dimensions():
        sizes = re.findall(
            r"xdg_toplevel#\d+\.configure\((\d+), (\d+), array", trace.read_text()
        )
        valid = [(int(w), int(h)) for w, h in sizes if int(w) > 0]
        if valid:
            return valid[-1]
        r = frame.get_component_iface().get_extents(0)
        return (r.width, r.height)

    def move(dx, dy):
        s.remote_call("NotifyPointerMotionRelative", "(dd)", (float(dx), float(dy)))
        time.sleep(0.07)
        point = None
        for line in cursor.read().splitlines():
            if re.search(r"wl_pointer#\d+\.leave\(", line):
                point = None
            m = re.search(
                r"wl_pointer#\d+\.(?:enter\(\d+, wl_surface#\d+, |motion\(\d+, )([\d.]+), ([\d.]+)\)",
                line,
            )
            if m:
                point = tuple(map(float, m.groups()))
        return point

    def target(x, y):
        move(-10000, -10000)
        for j in range(12):
            for i in range(13):
                point = move(150 if j % 2 == 0 else -150, 0)
                if point:
                    break
            if point:
                break
            point = move(0, 100)
            if point:
                break
        assert point, "Surface not found"
        for _ in range(4):
            if abs(point[0] - x) < 2 and abs(point[1] - y) < 2:
                return
            point = move(x - point[0], y - point[1]) or point
        raise RuntimeError(f"Could not target {(x, y)}; pointer at {point}")

    def button(down, code=272):
        s.remote_call("NotifyPointerButton", "(ib)", (code, down))
        time.sleep(0.07)

    def twice():
        for _ in range(2):
            button(True)
            button(False)
        time.sleep(0.35)

    time.sleep(0.5)
    w, h = dimensions()
    target(w // 4, 24)
    button(True)
    move(65, 40)
    button(False)
    assert re.search(r"xdg_toplevel#\d+\.move\(", trace.read_text())
    print("Header drag requested xdg_toplevel.move", flush=True)
    time.sleep(0.45)
    target(w // 4, 24)
    twice()
    assert dimensions() != (w, h)
    print("Maximised", dimensions(), flush=True)
    target(w // 4, 24)
    twice()
    assert dimensions() == (w, h)
    for name, fx, fy, dx, dy in [
        ("west", 0, 0.5, 22, 0),
        ("east", 1, 0.5, -22, 0),
        ("north", 0.5, 0, 0, 22),
        ("south", 0.5, 1, 0, -22),
        ("nw", 0, 0, 18, 18),
        ("ne", 1, 0, -18, 18),
        ("sw", 0, 1, 18, -18),
        ("se", 1, 1, -18, -18),
    ]:
        before = dimensions()
        w, h = before
        target(
            2 if fx == 0 else w - 3 if fx == 1 else w // 2,
            2 if fy == 0 else h - 3 if fy == 1 else h // 2,
        )
        button(True)
        move(dx, dy)
        button(False)
        time.sleep(0.3)
        after = dimensions()
        assert (not dx or after[0] != w) and (not dy or after[1] != h), (
            name,
            before,
            after,
        )
        print(name, before, "→", after, flush=True)
    target(240, 24)
    button(True, 273)
    button(False, 273)
    assert "show_window_menu(" in trace.read_text()
    print("Right-click requested xdg_toplevel.show_window_menu", flush=True)
    s.press("close")
    app.wait(8)
    saved = json.loads(state.read_text())
    assert (saved["width"], saved["height"]) == after
    print("Saved normal window dimensions", after, flush=True)
finally:
    s.close()

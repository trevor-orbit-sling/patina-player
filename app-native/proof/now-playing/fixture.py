#!/usr/bin/python3
"""Render a deterministic 400-line lyrics stress case in private Mutter."""
import sys
import re
import time
from pathlib import Path
from PIL import Image
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT
s = Session("now-playing-fixture")
try:
    s.prepare()
    s.env["WAYLAND_DEBUG"] = "1"
    s.start([ROOT / "target/debug/examples/np_fixture"], "fixture")
    s.find("Lyrics lines", timeout=30)
    time.sleep(1)
    raw = s.profile / "fixture.png"
    s.capture(raw)
    with Image.open(raw) as image:
        image.crop((0, 0, 1280, 800)).save(HERE / "worst-case-lyrics.png")
    # The fixture starts at the current cue. A wheel scroll must pause following.
    bounds = s.find("Lyrics lines").get_component_iface().get_extents(0)
    print("Lyrics bounds:", bounds.x, bounds.y, bounds.width, bounds.height, flush=True)
    trace = (s.profile / "fixture.log").open()
    trace.seek(0, 2)
    def move(dx, dy):
        s.remote_call("NotifyPointerMotionRelative", "(dd)", (float(dx), float(dy)))
        time.sleep(0.07)
        point = None
        for line in trace.read().splitlines():
            if re.search(r"wl_pointer#\d+\.leave\(", line): point = None
            match = re.search(r"wl_pointer#\d+\.(?:enter\(\d+, wl_surface#\d+, |motion\(\d+, )([\d.]+), ([\d.]+)\)", line)
            if match: point = tuple(map(float, match.groups()))
        return point
    move(-10000, -10000)
    point = None
    for row in range(12):
        for _ in range(13):
            point = move(150 if row % 2 == 0 else -150, 0)
            if point: break
        if point: break
        point = move(0, 100)
        if point: break
    assert point, "The pointer did not enter the private window"
    for _ in range(5):
        if abs(point[0] - 640) < 2 and abs(point[1] - 600) < 2: break
        point = move(640 - point[0], 600 - point[1]) or point
    assert abs(point[0] - 640) < 2 and abs(point[1] - 600) < 2, point
    s.remote_call("NotifyPointerAxisDiscrete", "(ui)", (0, 3))
    s.find("Back to current line")
    time.sleep(5.5)
    assert not any(name == "Back to current line" for name, _, _ in s.nodes()), "Wheel follow did not resume"
    s.remote_call("NotifyPointerAxisDiscrete", "(ui)", (0, 3))
    s.find("Back to current line")
    s.remote_call("NotifyPointerButton", "(ib)", (272, True))
    s.remote_call("NotifyPointerButton", "(ib)", (272, False))
    time.sleep(0.3)
    assert "FIXTURE_SEEK" in (s.profile / "fixture.log").read_text(), "Clicking a lyric did not seek"
    print("Pointer click sought a lyric", flush=True)
    s.key(0xFFE1, True); s.key(0xFFE1, False)
    time.sleep(0.2)
    assert s.find("Lyrics lines").get_component_iface().grab_focus()
    s.key(0xFF54, True); s.key(0xFF54, False)  # Down pauses following
    s.find("Back to current line")
    time.sleep(5.5)
    assert not any(name == "Back to current line" for name, _, _ in s.nodes()), "Following did not resume"
    s.key(0xFF54, True); s.key(0xFF54, False)
    s.key(0xFF0D, True); s.key(0xFF0D, False)  # Enter seeks the cursor
    time.sleep(0.4)
    log = (s.profile / "fixture.log").read_text()
    assert "FIXTURE_SEEK" in log, log
    s.press("Advance lyrics by half a second")
    s.find("0.5 s")
    print("Offset nudge displayed 0.5 s", flush=True)
    print([line for line in log.splitlines() if 'FIXTURE_SEEK' in line][-1], flush=True)
    print("Captured 400-line CJK/emoji fixture; wheel and keyboard following paused and resumed after idle", flush=True)
finally:
    s.close()

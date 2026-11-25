#!/usr/bin/python3
"""Capture Wayland damage for an artificial changing spectrum, in private Mutter."""
import os
import re
import sys
import time
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT
s = Session("now-playing-renderer-probe")
renderer = os.environ.get("PP_PROOF_RENDERER", "software")
try:
    s.prepare()
    s.env.update(WAYLAND_DEBUG="1", PP_PROOF_RENDERER=renderer, PP_PROOF_SPECTRUM="1")
    app = s.start([ROOT / "target/debug/examples/np_fixture"], "fixture")
    s.find("Lyrics lines", timeout=90)
    time.sleep(4)
    s.capture(HERE / f"renderer-{renderer}.png")
    app.terminate(); app.wait(10)
    log = (s.profile / "fixture.log").read_text()
    matches = re.findall(r"wl_surface#\d+\.damage_buffer\((-?\d+), (-?\d+), (\d+), (\d+)\)", log)
    counts = {}
    for rect in matches:
        key = ",".join(rect)
        counts[key] = counts.get(key, 0) + 1
    print(f"{renderer}: {len(matches)} damage-buffer calls; rectangles {counts}", flush=True)
    assert matches, "No Wayland damage-buffer calls were observed"
finally:
    s.close()

#!/usr/bin/python3
"""Capture deterministic lyric states using the native view, without a network fixture."""
import os
import sys
import time
from pathlib import Path
from PIL import Image
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT
s = Session("now-playing-matrix")
size = os.environ.get("PP_FIXTURE_SIZE", "1280x800")
w, h = map(int, size.split("x"))
checks = {"loading": "Loading lyrics…", "empty": "No lyrics for this song", "error": "Couldn't load lyrics", "plain": "Not synced", "synced": "Lyrics lines"}
try:
    s.prepare()
    out = HERE / "matrix"
    out.mkdir(exist_ok=True)
    for mode in ("light", "dark", "black"):
        for state, label in checks.items():
            s.env["PP_FIXTURE_MODE"] = mode
            s.env["PP_FIXTURE_STATE"] = state
            s.env["PP_FIXTURE_SIZE"] = size
            app = s.start([ROOT / "target/debug/examples/np_fixture"], f"{mode}-{state}")
            s.find(label, timeout=30)
            deadline = time.monotonic() + 15
            while True:
                rect = s.find("Patina Player", "frame").get_component_iface().get_extents(0)
                if (rect.width, rect.height) == (w, h):
                    break
                if time.monotonic() > deadline:
                    raise RuntimeError(f"Window size was {(rect.width, rect.height)}")
                time.sleep(0.2)
            time.sleep(0.3)
            raw = s.profile / "capture.png"
            s.capture(raw)
            with Image.open(raw) as image:
                image.crop((0, 0, w, h)).save(out / f"{mode}-{state}-{size}.png")
            print("Captured", mode, state, size, flush=True)
            app.terminate(); app.wait(10); time.sleep(0.5)
finally:
    s.close()

#!/usr/bin/python3
"""Walk the multi-credit artist picker in an isolated native fixture."""
import sys
import time
from pathlib import Path
from PIL import Image
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT
s = Session("now-playing-credits")
try:
    s.prepare()
    s.start([ROOT / "target/debug/examples/np_fixture"], "fixture")
    artist = s.find("About 山下 達郎 · Björk · 🎼", "button", timeout=30)
    s.press("About 山下 達郎 · Björk · 🎼")
    s.find("About 山下 達郎", "button")
    s.find("About Björk 🎼", "button")
    raw = s.profile / "credits.png"
    s.capture(raw)
    with Image.open(raw) as image:
        image.crop((0, 0, 1280, 800)).save(HERE / "credits.png")
    s.key(0xFFE1, True); s.key(0xFFE1, False)
    assert s.find("About 山下 達郎", "button").get_component_iface().grab_focus()
    time.sleep(0.3)
    s.capture(raw)
    with Image.open(raw) as image:
        image.crop((0, 0, 1280, 800)).save(HERE / "credits-focus.png")
    s.key(0xFF09, True); s.key(0xFF09, False)  # next artist
    time.sleep(0.3)
    s.key(0xFF0D, True); s.key(0xFF0D, False)
    time.sleep(0.4)
    assert "FIXTURE_INFO artist b" in (s.profile / "fixture.log").read_text()
    s.find("Open artist", "button")
    s.key(0xFF1B, True); s.key(0xFF1B, False)
    time.sleep(0.2)
    print("Keyboard selected the second credited artist and opened its information", flush=True)
finally:
    s.close()

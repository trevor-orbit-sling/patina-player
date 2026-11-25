#!/usr/bin/python3
"""Toggle the isolated GNOME motion preference while Now Playing is open."""
import subprocess
import sys
import time
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT
s = Session("now-playing-n5")
s.env["GSETTINGS_BACKEND"] = "keyfile"
def set_motion(enabled):
    subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "enable-animations", "true" if enabled else "false"], env=s.env, check=True)
try:
    set_motion(False)
    s.prepare()
    s.start([ROOT / "target/debug/patina-player-native"], "reduced-motion")
    s.find("Open Now Playing", timeout=30)
    s.press("Open Now Playing")
    s.find("Spectrum is off because reduced motion is enabled", timeout=15)
    print("Reduced motion disabled the spectrum", flush=True)
    set_motion(True)
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        if any(name in ("Turn spectrum on", "Turn spectrum off") for name, _, _ in s.nodes()):
            break
        time.sleep(0.2)
    else:
        raise RuntimeError("Spectrum did not update after the motion preference changed")
    print("Spectrum control updated after animations were enabled", flush=True)
finally:
    s.close()
    set_motion(True)

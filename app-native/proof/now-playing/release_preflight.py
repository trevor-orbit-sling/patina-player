#!/usr/bin/python3
"""Check live release spectrum wiring in a private desktop, without timing it."""
import sys
import time
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT
s = Session("now-playing-n5")
try:
    from performance_fixture import seed
    seed(s)
    s.prepare(); s.env["PATINA_NATIVE_SPECTRUM_TRACE"] = "1"
    s.start([ROOT / "target/release/patina-player-native"], "release-preflight")
    s.find("Open Now Playing", timeout=45)
    log = s.profile / "release-preflight.log"
    end = time.monotonic() + 90
    while "library sync complete" not in log.read_text() and time.monotonic() < end:
        time.sleep(0.5)
    assert "library sync complete" in log.read_text(), "Sync did not finish"
    s.press("Play"); s.find("Pause", timeout=30)
    s.press("Open Now Playing"); s.find("Turn spectrum off")
    log = s.profile / "release-preflight.log"
    end = time.monotonic() + 15
    while log.read_text().count("Spectrum input sample") < 3 and time.monotonic() < end:
        time.sleep(0.2)
    assert log.read_text().count("Spectrum input sample") >= 3, "No sustained spectrum input observed"
    s.press("Turn spectrum off"); s.find("Turn spectrum on")
    print("Release player opened Now Playing, received spectrum input and disabled it", flush=True)
finally:
    s.close()

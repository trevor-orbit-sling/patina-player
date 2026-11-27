#!/usr/bin/python3
"""Capture the first-run welcome screen."""
import os
import time
from session import Session, ROOT

s = Session(os.environ.get("PP_PROOF_PROFILE", "welcome-shot"))
try:
    s.prepare()
    s.start([ROOT / "target/debug/patina-player-native"], "app")
    s.find("Connect a server")
    time.sleep(1)
    out = ROOT / "app-native/proof/onboarding/welcome-badge.png"
    out.parent.mkdir(parents=True, exist_ok=True)
    s.capture(out)
    print("Screenshot", out.relative_to(ROOT), flush=True)
finally:
    s.close()

#!/usr/bin/python3
"""Capture the production shuffle settings components in a private headless session."""
import os
import sys
import time
from pathlib import Path
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from session import ROOT, Session

out = Path(__file__).resolve().parent
session = Session("shuffle-settings-" + str(os.getpid()))
try:
    session.prepare()
    for mode in ("light", "dark"):
        session.env["PP_SHUFFLE_PROOF_MODE"] = mode
        process = session.start([ROOT / "target/debug/examples/settings-states", "empty"], "shuffle-" + mode)
        session.find("Playback settings", timeout=30)
        session.find("Spread artists", timeout=30)
        time.sleep(0.5)
        stage = session.profile / (mode + ".png")
        session.capture(stage)
        with Image.open(stage) as image:
            image.crop((0, 0, 1280, 1400)).save(out / ("settings-" + mode + ".png"))
        print("shuffle settings", mode, "captured", flush=True)
        process.terminate()
        process.wait(timeout=10)
finally:
    session.close()

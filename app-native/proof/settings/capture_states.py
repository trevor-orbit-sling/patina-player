#!/usr/bin/python3
"""Headless visual coverage for transient or exceptional models that are hard to stop on in the player."""

import os
from pathlib import Path
import sys
import time

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from session import ROOT, Session

out = Path(__file__).resolve().parent
session = Session("settings-models-" + str(os.getpid()))
cases = {
    "loading": ["General", "Playback", "Now Playing", "About", "Styles"],
    "empty": ["Playback", "About", "Styles"],
    "error": ["General", "Playback", "Now Playing", "About", "Styles"],
    "worst": ["General", "Playback", "Now Playing", "Shortcuts", "About", "Styles"],
}
try:
    session.prepare()
    for state, pages in cases.items():
        process = session.start(
            [ROOT / "target/debug/examples/settings-states", state], "fixture-" + state
        )
        session.find("General", "page tab", timeout=25)
        for name in pages:
            if not any(n == name + " settings" for n, _, _ in session.nodes()):
                session.press(name)
            session.find(name + " settings")
            time.sleep(0.2)
            rect = (
                session.find("Patina Player", "frame")
                .get_component_iface()
                .get_extents(0)
            )
            assert (rect.width, rect.height) == (1280, 800), (rect.width, rect.height)
            target = out / (
                "fixture-"
                + state
                + "-"
                + name.lower().replace(" ", "-")
                + "-1280x800.png"
            )
            stage = session.profile / "stage.png"
            session.capture(stage)
            with Image.open(stage) as im:
                im.crop((0, 0, 1280, 800)).save(target)
            print(target.name, "host load", os.getloadavg(), flush=True)
        process.terminate()
        process.wait(timeout=10)
finally:
    session.close()

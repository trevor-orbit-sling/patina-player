"""Capture native references using existing binaries inside the repository's headless session."""
import argparse
import json
from pathlib import Path
import sys
import time

from PIL import Image

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "app-native/proof"))
from session import Session

COVERS = {"playing": "night-ferry", "lyrics": "night-ferry", "long": "night-ferry",
          "pale": "tidal-atlas", "dark": "after-dark"}
CUES = [(0, "The ferry leaves before the light"), (16, "A gull lifts from the railing"),
        (32, "The ropes come up in coils"), (48, "Our wake runs through the harbour"),
        (64, "The empty slips fall quiet"), (78, "One last lamp along the quay"),
        (92, "I count the windows on the hillside"), (99, "Till the river turns to sea"),
        (104, "Your coat still smells of cedar")]


def capture(binaries, output):
    output.mkdir(parents=True, exist_ok=True)
    session = Session("tv-look")
    cues = session.profile / "cues.json"
    cues.write_text(json.dumps(CUES))
    session.env.update(PP_FIXTURE_MODE="dark", PP_FIXTURE_STATIC="1", PP_FIXTURE_MAXIMIZED="1",
                       PP_FIXTURE_LAYOUT="c", PP_FIXTURE_SIZE="1920x1080")
    try:
        session.prepare()
        for state, sleeve in [*COVERS.items(), ("idle", None)]:
            if sleeve:
                cover = session.profile / (sleeve + ".png")
                with Image.open(ROOT / "cast-receiver/mock" / (sleeve + ".webp")) as image:
                    image.save(cover)
                session.env.update(PP_FIXTURE_COVER=str(cover), PP_FIXTURE_NEXT_COVER=str(cover))
                if state == "long":  # The fixture's built-in long CJK/Latin metadata.
                    session.env.pop("PP_FIXTURE_CUES", None)
                else:
                    session.env["PP_FIXTURE_CUES"] = str(cues)
                app = session.start([binaries / "np_fixture"], state)
            else:
                app = session.start([binaries / "settings-states", "empty"], state)
            session.find("Patina Player", "frame", timeout=20)
            if sleeve:
                if state != "lyrics" and any(label == "Hide lyrics" for label, _, _ in session.nodes()):
                    session.press("Hide lyrics")
                    session.find("Show lyrics")
                session.press("Play")
                session.find("Pause")
            else:
                session.key(0xFFE1, True)
                session.key(0xFFE1, False)
                time.sleep(.2)
                session.chord(0xFFE3, ord("n"))
                session.find("Nothing is playing")
            time.sleep(.65)
            session.capture(output / f"desktop-{state}.png")
            app.terminate()
            app.wait(timeout=10)
    finally:
        session.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", type=Path, help="Directory containing np_fixture and settings-states")
    parser.add_argument("output", type=Path, help="Destination for the six native PNGs")
    args = parser.parse_args()
    capture(args.binaries.resolve(), args.output.resolve())

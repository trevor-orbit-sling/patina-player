#!/usr/bin/python3
"""Capture the native A/B/C layouts alongside their approved mockup shots."""

import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from interactions import ROOT, Session, Walk, mockup_fixture, until


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "design/mockups/proof")
    destination = parser.parse_args().out
    destination.mkdir(parents=True, exist_ok=True)
    session = Session("now-playing-v2-matrix")
    try:
        session.prepare()
        binary = ROOT / "target/debug/examples/np_fixture"
        walk = Walk(session, binary)
        session.env.update(mockup_fixture(session.profile))
        session.env.update(PP_FIXTURE_SIZE="1744x921", PP_FIXTURE_MAXIMIZED="1")
        for variant in "abc":
            for mode in ("light", "dark"):
                name = f"native-{variant}-{mode}-warm-1744x921"
                session.env.update(PP_FIXTURE_LAYOUT=variant, PP_FIXTURE_MODE=mode)
                walk.start(log=name)
                walk.node("Synced lyrics")
                walk.node("Line 14 of 40")
                until(
                    lambda: walk.dimensions() == (1744, 921), "Unexpected fixture size"
                )
                walk.screenshot(name)
                (destination / f"{name}.png").write_bytes(
                    (session.profile / f"{name}.png").read_bytes()
                )
                walk.app.terminate()
                walk.app.wait(15)
    finally:
        session.close()


if __name__ == "__main__":
    main()

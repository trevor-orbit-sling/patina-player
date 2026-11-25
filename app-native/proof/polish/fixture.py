"""Capture lyric edge cases and measure the §5 composition in private Mutter."""

import os
import sys
import time
from pathlib import Path
from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT

size = os.environ["PP_HEADLESS_SIZE"]
w, h = map(int, size.split("x"))
s = Session("polish-fixture-" + size)
out = HERE / "fixtures"
out.mkdir(exist_ok=True)
source = ROOT / "app/src/lib/api/mock/covers/vespertine.png"
try:
    s.prepare()
    landscape = s.profile / "landscape.png"
    with Image.open(source) as im:
        im.crop((0, im.height // 4, im.width, im.height * 3 // 4)).save(landscape)
    for mode in ("light", "dark", "black"):
        cases = ["square", "landscape"]
        if size in ("1280x800", "1744x921"):
            cases += ["synced-split", "synced-immersive", "loading", "error", "plain"]
        for case in cases:
            path = out / f"{case}-{mode}-{size}.webp"
            if path.exists():
                continue
            s.env.update(
                PP_FIXTURE_SIZE=size,
                PP_FIXTURE_MODE=mode,
                PP_FIXTURE_MAXIMIZED="1",
                PP_FIXTURE_STATE=case
                if case in ("loading", "error", "plain")
                else "synced",
                PP_FIXTURE_COVER=str(landscape if case == "landscape" else source),
            )
            for flag, active in [
                ("PP_FIXTURE_PLAYER", case in ("square", "landscape")),
                ("PP_FIXTURE_IMMERSIVE", case == "synced-immersive"),
            ]:
                if active:
                    s.env[flag] = "1"
                else:
                    s.env.pop(flag, None)
            app = s.start(
                [ROOT / "target/debug/examples/np_fixture"], case + "-" + mode
            )
            try:
                label = {
                    "loading": "Loading lyrics…",
                    "error": "Couldn't load lyrics",
                    "plain": "Not synced",
                    "square": "Show lyrics",
                    "landscape": "Show lyrics",
                }.get(case, "Lyrics lines")
                s.find(label, timeout=40)
                time.sleep(0.55)
                frame = (
                    s.find("Patina Player", "frame")
                    .get_component_iface()
                    .get_extents(1)
                )
                assert (frame.width, frame.height) == (w, h), (
                    frame.width,
                    frame.height,
                )
                if case in ("square", "landscape"):
                    art = max(
                        (
                            n.get_component_iface().get_extents(1)
                            for title, _, n in s.nodes()
                            if title == "Show lyrics"
                        ),
                        key=lambda r: r.width,
                    )
                    if w >= 1100:
                        side = (
                            s.find("Playback position")
                            .get_component_iface()
                            .get_extents(1)
                        )
                    else:
                        side = next(
                            n.get_component_iface().get_extents(1)
                            for text, kind, n in s.nodes()
                            if kind == "label" and text.startswith("東京の夜")
                        )

                    if w >= 1100:
                        # The landscape jacket fills the slot width. The side starts at the waveform.
                        left, right = art.x, w - (side.x + side.width)
                        assert (
                            abs(left - right) <= 8
                            and abs(side.x - art.x - art.width - 48) <= 2
                        ), (left, right, art.x, side.x)
                    else:
                        left, right = side.x, w - side.x - side.width
                        assert (
                            abs(left - right) <= 8 and side.y >= art.y + art.height
                        ), (left, right)
                    print(size, mode, case, "margins", left, right, flush=True)
                raw = s.profile / "capture.png"
                s.capture(raw)
                with Image.open(raw) as im:
                    im.crop((0, 0, w, h)).save(path, quality=90, method=2)
            finally:
                app.terminate()
                app.wait(12)
finally:
    s.close()

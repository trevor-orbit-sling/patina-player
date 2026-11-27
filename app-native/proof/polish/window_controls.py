"""Check the compositor-configured sides, order, and actual window-control faces."""

import os
import sys
import time
from pathlib import Path
from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session

binary = Path(sys.argv[1]).resolve()
out = HERE / "fixtures"
out.mkdir(exist_ok=True)
for layout, key in [
    (":minimize,maximize,close", "right"),
    ("close,minimize:maximize", "split"),
    ("appmenu:close", "close"),
]:
    if key != sys.argv[2]:
        continue
    s = Session("polish-buttons-" + key)
    try:
        s.prepare()
        s.env["PATINA_BUTTON_LAYOUT"] = layout
        app = s.start([binary], "controls")
        s.find("Connect a server", timeout=30)
        time.sleep(0.25)
        frame = s.find("Patina Player", "frame").get_component_iface().get_extents(1)
        positions = sorted(
            (n.get_component_iface().get_extents(1).x, name)
            for name, role, n in s.nodes()
            if role == "button" and name in ("minimize", "maximize", "close")
        )
        expected = [
            [b for b in side.split(",") if b in ("minimize", "maximize", "close")]
            for side in layout.split(":")
        ]
        assert [
            [name for x, name in positions if x < frame.width / 2],
            [name for x, name in positions if x >= frame.width / 2],
        ] == expected, (layout, positions)
        stage = s.profile / "title.png"
        s.capture(stage)
        with Image.open(stage) as im:
            width = im.getbbox()[2]
            for x, name in positions:
                assert x + 32 <= width, (name, x, width)
                ink = im.crop((x + 10, 16, x + 22, 28)).convert("L").getextrema()
                assert ink[1] - ink[0] > 20, (name, ink)
            im.crop((0, 0, width, 44)).save(
                out / f"window-buttons-{key}.webp", quality=96
            )
        if key == "split":
            s.press("maximize")
            time.sleep(0.35)
            s.press("maximize")
            time.sleep(0.35)
        s.press("close")
        app.wait(15)
        print(layout, positions, flush=True)
    finally:
        s.close()

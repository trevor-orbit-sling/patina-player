#!/usr/bin/python3
"""Read real window controls driven by a private Settings portal, then a tiling environment."""

import time
from session import Session, ROOT

s = Session("desktop")
try:
    s.prepare()
    s.env.pop("PATINA_BUTTON_LAYOUT", None)
    s.env.update(PP_FAKE_LAYOUT="close:minimize,maximize", XDG_CURRENT_DESKTOP="GNOME")
    s.start(["/usr/bin/python3", ROOT / "spikes/native-risk/fake-portal.py"], "portal")
    time.sleep(0.4)

    def controls():
        return [
            l
            for l, k, _ in s.nodes()
            if k == "button" and l in ("minimize", "maximize", "close")
        ]

    p = s.start([ROOT / "target/debug/patina-player-native"], "gnome")
    s.find("Connect a server")
    s.find("minimize")
    assert controls() == ["close", "minimize", "maximize"], controls()
    print("Private portal layout returned", controls(), flush=True)
    s.press("close")
    p.wait(8)
    s.env["XDG_CURRENT_DESKTOP"] = "sway"
    s.start([ROOT / "target/debug/patina-player-native"], "tiling")
    s.find("Connect a server")
    time.sleep(0.4)
    assert controls() == [], controls()
    print("Tiling environment has no window buttons", flush=True)
finally:
    s.close()

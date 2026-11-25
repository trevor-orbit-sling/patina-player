#!/usr/bin/python3
"""Exercise the shortcut, page history, queue and single-instance forwarding on the synced profile."""

import os
import subprocess as sp
import time
from session import Session, ROOT

s = Session(os.environ.get("PP_PROOF_PROFILE", "full-library"))
try:
    s.prepare()
    p = s.start([ROOT / "target/debug/patina-player-native"], "keyboard")
    s.find("Jump")
    s.find("Albums · 8,003", timeout=20)
    s.find("Tracks · 100,006", timeout=20)
    print("Visible sidebar totals: 8,003 albums; 100,006 tracks.", flush=True)
    s.ctrl_k()
    s.find("Jump search")
    print("Ctrl+K opened Jump search", flush=True)
    s.key(0xFF1B, True)
    s.key(0xFF1B, False)
    time.sleep(0.3)
    assert all(n != "Jump search" for n, _, _ in s.nodes())
    s.press("Settings")
    s.find("Theme mode")
    s.press("Server")
    s.find("Server write permissions")
    s.press("Back")
    s.find("Theme mode")
    s.press("Forward")
    s.find("Server write permissions")
    s.press("Toggle queue")
    s.find("The queue is empty")
    s.press("Close queue")
    sp.run(
        [ROOT / "target/debug/patina-player-native", "--show"],
        env=s.env,
        check=True,
        timeout=4,
    )
    assert p.poll() is None
    print(
        "Escape, Settings tabs, Back/Forward, queue toggle and second-instance --show passed.",
        flush=True,
    )
finally:
    s.close()

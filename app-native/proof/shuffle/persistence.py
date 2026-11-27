#!/usr/bin/python3
"""Exercise shuffle settings against a private profile and the dev Navidrome."""
import json
import os
import subprocess as sp
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from session import Atspi, ROOT, Session

session = Session("shuffle-prefs-" + str(os.getpid()))
config = Path(session.env["PATINA_CONFIG_DIR"])
config.mkdir(exist_ok=True)

def wait_for(predicate, message, timeout=60):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        try:
            if predicate():
                return
        except (FileNotFoundError, KeyError, json.JSONDecodeError):
            pass
        time.sleep(.2)
    raise RuntimeError(message)

def labels():
    return [(name, role) for name, role, _ in session.nodes()]

def bootstrap():
    session.find("Patina Player", "frame", timeout=30)
    wait_for(lambda: any(n in {"Jump", "Connect a server"} for n, _ in labels()), "bootstrap", 90)
    if ("Connect a server", "button") in labels():
        session.press("Connect a server")
        session.fill("Server address", "http://127.0.0.1:4533")
        session.fill("Username", "admin")
        session.fill("Password or API key", "patina-dev-only")
        session.press("Allow plain HTTP")
        session.press("Test connection")
        wait_for(lambda: any(n.startswith("navidrome ") for n, _ in labels()), "connection test", 30)
        time.sleep(.5)
        session.press("Connect")
        session.find("Sync your library", timeout=30)
        wait_for(lambda: any(n.startswith("Continue") and role == "button" for n, role in labels()), "sync step", 90)
        session.press(next(n for n, role in labels() if n.startswith("Continue") and role == "button"))
        session.press("Open Home")
    session.find("Jump", timeout=60)

def playback():
    session.press("Settings")
    session.press("Playback")
    session.find("Spread artists", timeout=30)

def pref():
    return json.loads((config / "prefs.json").read_text())["shuffle"]

try:
    session.prepare()
    process = session.start([ROOT / "target/debug/patina-player-native"], "first")
    bootstrap()
    playback()
    toggle = next(node for name, _, node in session.nodes() if name == "Spread artists" and node.get_action_iface())
    assert toggle.get_component_iface().grab_focus()
    session.key(0x20, True)
    session.key(0x20, False)
    wait_for(lambda: pref()["spreadArtists"] is False, "artist preference did not save")
    session.press("7 days")
    wait_for(lambda: pref()["avoidRecentDays"] == 7, "recent preference did not save")
    session.press("Starred")
    wait_for(lambda: pref()["favour"] == "starred", "favour preference did not save")
    print("saved shuffle settings", pref(), flush=True)
    process.terminate()
    process.wait(timeout=15)
    process = session.start([ROOT / "target/debug/patina-player-native"], "restart")
    bootstrap()
    playback()
    assert pref()["spreadArtists"] is False and pref()["avoidRecentDays"] == 7 and pref()["favour"] == "starred"
    def checked(name):
        node = next(node for label, _, node in session.nodes() if label == name and node.get_action_iface())
        return node.get_state_set().contains(Atspi.StateType.CHECKED)
    wait_for(lambda: not checked("Spread artists") and checked("7 days") and checked("Starred"), "restored controls", 30)
    print("shuffle preferences and controls survived restart; keyboard switch passed", flush=True)
    process.terminate()
    process.wait(timeout=15)
    refill = sp.run([ROOT / "target/debug/examples/shuffle-refill"], env=session.env, capture_output=True, text=True, timeout=240)
    print(refill.stdout, flush=True)
    if refill.returncode:
        print(refill.stderr, flush=True)
        raise RuntimeError(f"refill proof exited {refill.returncode}")
finally:
    session.close()

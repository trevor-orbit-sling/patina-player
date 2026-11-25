#!/usr/bin/python3
"""Exercise format probing and the next/now quality choices on the dev fixture."""
import json
import sys
import time
from pathlib import Path
from PIL import Image
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT, Atspi
s = Session("now-playing-n5")
prefs = s.profile / "config/player/prefs.json"
original = prefs.read_text() if prefs.exists() else None

def open_quality():
    label = next(n for n, _, _ in s.nodes() if n.startswith("Stream quality:"))
    s.key(0xFFE1, True); s.key(0xFFE1, False)
    assert s.find(label).get_component_iface().grab_focus()
    s.key(0xFF0D, True); s.key(0xFF0D, False)
    s.find("Stream quality")

def available(name):
    for label, role, node in s.nodes():
        if role == "radio button" and label.startswith(name) and node.get_state_set().contains(Atspi.StateType.ENABLED):
            return label
    return None

try:
    s.prepare()
    s.start([ROOT / "target/debug/patina-player-native"], "quality-walk")
    s.find("Open Now Playing", timeout=30)
    s.press("Open Now Playing")
    slider = s.find("Playback position", "slider")
    s.key(0xFFE1, True); s.key(0xFFE1, False)
    time.sleep(0.2)
    assert slider.get_component_iface().grab_focus()
    time.sleep(0.3)
    assert s.find("Playback position", "slider").get_state_set().contains(Atspi.StateType.FOCUSED), "Slider did not take focus"
    s.key(0xFF50, True); s.key(0xFF50, False)  # Home
    time.sleep(0.2)
    s.key(0xFF53, True); s.key(0xFF53, False)  # Right: +5 s
    s.find("0:05", timeout=10)
    open_quality()
    s.press("Convert on the server")
    deadline = time.monotonic() + 30
    choice = None
    while time.monotonic() < deadline:
        choice = next((label for name in ("Opus", "MP3", "AAC") if (label := available(name))), None)
        if choice: break
        time.sleep(0.2)
    if not choice:
        print("No usable conversion format was offered:", [(n, k) for n,k,_ in s.nodes() if any(x in n for x in ("server", "Opus", "MP3", "AAC"))], flush=True)
        sys.exit(2)
    s.press(choice)
    assert any("86 MB per hour" in n for n,_,_ in s.nodes()), "Missing 192 kbps estimate"
    group = s.find("Conversion format")
    assert group.get_component_iface().grab_focus()
    s.key(0xFF53, True); s.key(0xFF53, False)
    time.sleep(0.2)
    checked = [(n, node.get_state_set().contains(Atspi.StateType.ENABLED)) for n,role,node in s.nodes() if role == "radio button" and node.get_state_set().contains(Atspi.StateType.CHECKED)]
    assert all(enabled for _, enabled in checked), checked
    s.press(choice)
    raw = s.profile / "quality-convert.png"; s.capture(raw)
    with Image.open(raw) as image: image.crop((0, 0, 1280, 800)).save(HERE / "quality-convert.png")
    print("Format arrow key skipped unavailable options", flush=True)
    s.press("From the next song")
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if prefs.exists() and json.loads(prefs.read_text()).get("transcode"):
            break
        time.sleep(0.2)
    else: raise RuntimeError("The next-song selection was not saved")
    print("Next-song conversion saved:", choice, flush=True)
    open_quality()
    s.press("This song now")
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        names = [n for n,_,_ in s.nodes()]
        if any(n.startswith("Stream quality:") and choice.split(" · ")[0].lower() in n.lower() for n in names):
            break
        time.sleep(0.2)
    else: raise RuntimeError("The current stream did not switch to the selected format")
    s.find("0:05", timeout=10)
    raw = s.profile / "quality-converted.png"; s.capture(raw)
    with Image.open(raw) as image: image.crop((0, 0, 1280, 800)).save(HERE / "quality-converted.png")
    print(f"Current song switched at the retained 0:05 position; selected {choice}", flush=True)
finally:
    s.close()
    if original is None:
        if prefs.exists():
            # This file was created by this proof inside its private profile.
            prefs.unlink()
    else:
        prefs.write_text(original)

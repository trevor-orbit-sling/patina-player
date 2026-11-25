#!/usr/bin/python3
"""Exercise Now Playing on isolated Mutter, using only the local Navidrome fixture."""
import json
import hashlib
import sqlite3
import os
import sys
import time
from pathlib import Path
from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT, Atspi

s = Session(os.environ.get("PP_PROOF_PROFILE", "now-playing-n5"))
PREFIX = "sine-" if os.environ.get("PP_PROOF_SINE") else ""

def seed_sine_queue():
    # Only our private mirror and profile are changed; the dev server is read-only here.
    db = sqlite3.connect(s.profile / "config/player/library.sqlite", timeout=30)
    rows = db.execute("SELECT server,id,parent FROM items WHERE kind='track' AND title LIKE 'Continuous Sine Part %' ORDER BY title").fetchall()
    assert len(rows) == 3, rows
    server, _, album = rows[0]
    db.execute("UPDATE items SET cover=? WHERE server=? AND (id=? OR parent=?)", ("proof-sine-cover", server, album, album))
    db.commit(); db.close()
    cache = s.profile / "config/player/cache/covers"
    cache.mkdir(parents=True, exist_ok=True)
    art = (ROOT / "app/src/lib/api/mock/covers/vespertine.png").read_bytes()
    for size in [96, 144, 256, 1024]:
        key = hashlib.sha256(b"thumbnail-v1" + server.encode() + size.to_bytes(4, "big") + b"proof-sine-cover").hexdigest()
        (cache / key).write_bytes(art)
    path = s.profile / "config/player/views.json"
    prefs = json.loads(path.read_text())
    prefs["session.queue"] = {"ids": [row[1] for row in rows], "index": 0, "positionSecs": 0}
    prefs.setdefault("ui", {})["spectrum"] = {"on": True}
    path.write_text(json.dumps(prefs))

def start(w, h):
    config = s.profile / "config/player"
    config.mkdir(exist_ok=True)
    (config / "window.json").write_text(json.dumps(dict(width=w, height=h, maximised=False, x=None, y=None, sidebar_width=232, queue_width=320)))
    return s.start([ROOT / "target/debug/patina-player-native"], f"native-{w}")

def onboard():
    s.press("Get started")
    s.fill("Server address", "http://127.0.0.1:4533")
    s.fill("Username", "admin")
    s.fill("Password or API key", "patina-dev-only")
    s.press("Allow plain HTTP")
    s.press("Test connection")
    time.sleep(1)
    s.press("Connect")
    s.find("Sync your library", timeout=30)
    s.press("Continue while syncing")
    s.press("Open Home")
    s.find("Jump", timeout=30)

def play_album():
    deadline = time.monotonic() + 1200
    while time.monotonic() < deadline:
        if any(name == "Open Now Playing" and role == "button" for name, role, _ in s.nodes()) and any(name.startswith("Stream quality:") for name, _, _ in s.nodes()):
            print("Using restored, paused dev-fixture queue", flush=True)
            return
        tiles = [(name, node) for name, role, node in s.nodes() if role == "button" and name.startswith("Synthetic Album ") and " · " in name]
        if tiles:
            title = tiles[0][0].split(" · ", 1)[0]
            tiles[0][1].get_component_iface().grab_focus()
            time.sleep(0.2)
            plays = [name for name, _, node in s.nodes() if name == "Play " + title and node.get_action_iface()]
        else:
            plays = []
        if plays:
            # The dev corpus has no cover art. Add one tracked mock cover to this
            # private mirror and its private cache; the server is not modified.
            album = plays[0][len("Play "):]
            db = sqlite3.connect(s.profile / "config/player/library.sqlite", timeout=30)
            row = db.execute("SELECT server,id FROM items WHERE kind='album' AND title=? LIMIT 1", (album,)).fetchone()
            if row is None:
                db.close()
                time.sleep(2)
                continue
            server, album_id = row
            db.execute("UPDATE items SET cover=? WHERE server=? AND (id=? OR parent=?)", ("proof-cover", server, album_id, album_id))
            db.commit()
            db.close()
            cache = s.profile / "config/player/cache/covers"
            cache.mkdir(parents=True, exist_ok=True)
            art = (ROOT / "app/src/lib/api/mock/covers/vespertine.png").read_bytes()
            for size in [96, 144, 256, 1024]:
                key = hashlib.sha256(b"thumbnail-v1" + server.encode() + size.to_bytes(4, "big") + b"proof-cover").hexdigest()
                (cache / key).write_bytes(art)
            s.find(tiles[0][0], "button").get_component_iface().grab_focus()
            time.sleep(0.2)
            s.press(plays[0])
            s.find("Pause", timeout=30)
            s.press("Pause")
            print("Paused", plays[0], "with a mock cover in the isolated cache", flush=True)
            return
        time.sleep(2)
    raise RuntimeError("The dev library did not expose a playable album")

def screenshot(name, w, h):
    deadline = time.monotonic() + 15
    while True:
        rect = s.find("Patina Player", "frame").get_component_iface().get_extents(0)
        if (rect.width, rect.height) == (w, h):
            break
        if time.monotonic() > deadline:
            raise RuntimeError(f"Window size: {(rect.width, rect.height)}, expected {(w, h)}")
        time.sleep(0.2)
    raw = s.profile / "capture.png"
    s.capture(raw)
    with Image.open(raw) as image:
        image.crop((0, 0, w, h)).save(HERE / f"{PREFIX}{name}-{w}x{h}.png")
    print("Captured", name, w, h, flush=True)

try:
    if os.environ.get("PP_PROOF_SINE"):
        seed_sine_queue()
    s.prepare()
    sizes = [(1280, 800), (1744, 921)]
    if os.environ.get("PP_PROOF_SIZE"):
        sizes = [tuple(map(int, os.environ["PP_PROOF_SIZE"].split("x")))]
    for w, h in sizes:
        app = start(w, h)
        s.find("Patina Player", "frame", timeout=30)
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            names = [name for name, _, _ in s.nodes()]
            if "Get started" in names:
                onboard()
                break
            if "Jump" in names:
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("The app did not reach onboarding or Home")
        play_album()
        for mode in ["Light", "Dark", "Black"]:
            s.press("Settings")
            s.find("Theme mode")
            s.press(mode)
            time.sleep(0.4)
            s.press("Back")
            s.find("Open Now Playing")
            s.press("Open Now Playing")
            s.find("Back to library")
            time.sleep(0.5)
            screenshot(mode.lower(), w, h)
            quality = next(n for n, _, _ in s.nodes() if n.startswith("Stream quality:"))
            s.key(0xFFE1, True); s.key(0xFFE1, False)
            time.sleep(0.2)
            trigger = s.find(quality)
            assert trigger.get_component_iface().grab_focus()
            s.key(0xFF0D, True); s.key(0xFF0D, False)
            s.find("Stream quality")
            screenshot("quality-" + mode.lower(), w, h)
            s.key(0xFF1B, True); s.key(0xFF1B, False)
            time.sleep(0.3)
            assert not any(n == "Stream quality" for n, _, _ in s.nodes()), "Escape did not close quality"
            assert s.find(quality).get_state_set().contains(Atspi.StateType.FOCUSED), "Escape did not restore chip focus"
            if os.environ.get("PP_PROOF_SINE"):
                for label, action, tag in [("About The Sine Suite", "Open album", "album"), ("About Patina Test Ensemble", "Open artist", "artist")]:
                    assert s.find(label).get_component_iface().grab_focus()
                    s.key(0xFF0D, True); s.key(0xFF0D, False)
                    s.find(action)
                    time.sleep(0.3)
                    screenshot("info-" + tag + "-" + mode.lower(), w, h)
                    s.key(0xFF1B, True); s.key(0xFF1B, False)
                    time.sleep(0.2)
                    assert not any(n == action for n, _, _ in s.nodes()), f"Escape did not close {tag}"
            s.press("Show lyrics")
            s.find("Lyrics")
            screenshot("lyrics-split-" + mode.lower(), w, h)
            assert s.find("Lyrics layout").get_component_iface().grab_focus()
            time.sleep(0.2)
            s.key(0xFF53, True); s.key(0xFF53, False)  # Right: Immersive
            time.sleep(0.5)
            assert s.find("Immersive", "radio button").get_state_set().contains(Atspi.StateType.CHECKED)
            screenshot("lyrics-immersive-" + mode.lower(), w, h)
            s.key(0xFF51, True); s.key(0xFF51, False)  # Left: Split
            s.press("Hide lyrics")
            if mode == "Dark":
                s.key(ord("l"), True); s.key(ord("l"), False)
                s.find("Lyrics")
                s.key(ord("l"), True); s.key(ord("l"), False)
                assert not any(n == "Lyrics" and role == "label" for n, role, _ in s.nodes()), "L did not hide lyrics"
            if mode == "Dark" and w == 1280:
                s.press("Toggle queue")
                s.find("Close queue")
                screenshot("queue", w, h)
                s.press("Close queue")
                s.press("Open mini player")
                s.find("Return to main window")
                deadline = time.monotonic() + 10
                while True:
                    rect = s.find("Patina Player", "frame").get_component_iface().get_extents(0)
                    if rect.width <= 400 and rect.height <= 160:
                        break
                    if time.monotonic() > deadline:
                        raise RuntimeError(f"Mini-player size was {(rect.width, rect.height)}")
                    time.sleep(0.2)
                raw = s.profile / "mini.png"
                s.capture(raw)
                with Image.open(raw) as image:
                    image.crop((0, 0, rect.width, rect.height)).save(HERE / "mini.png")
                s.press("Return to main window")
                s.find("Back to library")
                print("Keyboard quality open/Escape, lyrics layouts and mini-player checked", flush=True)
            s.press("Back to library")
        s.press("close")
        app.wait(10)
finally:
    s.close()

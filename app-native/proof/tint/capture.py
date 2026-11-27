#!/usr/bin/python3
"""Play a tagged cover on a private audio sink, switch theme in Settings and capture Home."""

import json
import os
import sys
import time
import urllib.request
import urllib.error
from PIL import Image
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from session import Session, ROOT, OUT, GLib

s = Session(os.environ.get("PP_PROOF_PROFILE", "tint"))


def ready_fixture():
    s.start([sys.executable, OUT / "art-server.py"], "art-server")
    base = "http://127.0.0.1:14533"
    for _ in range(100):
        try:
            urllib.request.urlopen(base + "/app/", timeout=2).close()
            break
        except OSError:
            time.sleep(0.2)
    req = urllib.request.Request(
        base + "/auth/createAdmin",
        data=json.dumps({"username": "admin", "password": "patina-dev-only"}).encode(),
        headers={"Content-Type": "application/json"},
    )
    try:
        urllib.request.urlopen(req).close()
    except urllib.error.HTTPError as e:
        if e.code != 403:
            raise

    import hashlib
    from urllib.parse import urlencode

    params = dict(
        u="admin",
        s="fixture",
        t=hashlib.md5(b"patina-dev-onlyfixture").hexdigest(),
        v="1.16.1",
        c="shell-proof",
        f="json",
    )
    url = base + "/rest/"
    urllib.request.urlopen(url + "startScan?" + urlencode(params)).close()
    for _ in range(150):
        albums = (
            json.load(
                urllib.request.urlopen(
                    url + "getAlbumList2?" + urlencode(dict(params, type="newest"))
                )
            )["subsonic-response"]
            .get("albumList2", {})
            .get("album", [])
        )
        if len(albums) == 6 and all(a.get("coverArt") for a in albums):
            break
        time.sleep(0.2)
    else:
        raise RuntimeError("Local art fixture was not scanned")


def start_app(w, h):
    config = s.profile / "config/player"
    config.mkdir(exist_ok=True)
    state = dict(
        width=w,
        height=h,
        maximised=False,
        x=None,
        y=None,
        sidebar_width=232,
        queue_width=320,
    )
    (config / "window.json").write_text(json.dumps(state))
    p = s.start([ROOT / "target/debug/patina-player-native"], f"app-{w}")
    return p


def onboard():
    s.press("Connect a server")
    s.fill("Server address", "http://127.0.0.1:14533")
    s.fill("Username", "admin")
    s.fill("Password or API key", "patina-dev-only")
    s.press("Allow plain HTTP")
    s.press("Test connection")
    time.sleep(0.7)
    s.press("Connect")
    s.find("Sync your library")
    time.sleep(0.5)
    label = next(
        n for n, k, _ in s.nodes() if n.startswith("Continue") and k == "button"
    )
    s.press(label)
    s.find("Make Patina yours")
    s.press("Open Home")
    s.find("Jump")


def play_cover(album="Night Lines"):
    end = time.monotonic() + 12
    while time.monotonic() < end:
        for name, kind, n in s.nodes():
            if name.startswith(album + " ·") and kind == "button":
                assert n.get_component_iface().grab_focus()
                time.sleep(0.2)
                s.press("Play " + album)
                s.find("Pause", timeout=12)
                return
        time.sleep(0.2)
    raise RuntimeError("Missing album tile: " + album)


def screenshot(name, w, h):
    rect = s.find("Patina Player", "frame").get_component_iface().get_extents(0)
    assert (rect.width, rect.height) == (w, h), (rect.width, rect.height, w, h)
    path = OUT / "tint" / f"{name}-{w}x{h}.png"
    stage = s.profile / "window.png"
    s.capture(stage)
    # Mutter RecordWindow places the unscaled window at (0,0) on the monitor-sized stream.
    with Image.open(stage) as img:
        assert img.width >= w and img.height >= h
        img.crop((0, 0, w, h)).save(path)
    print(path.name, flush=True)



def lower(label):
    s.remote_call("NotifyPointerMotionRelative", "(dd)", (-10000.0, -10000.0))
    s.remote_call("NotifyPointerMotionRelative", "(dd)", (650.0, 450.0))
    # Start from the top, then use small steps so a control cannot be skipped
    # while the native settings viewport is settling.
    for _ in range(12):
        s.remote_call("NotifyPointerAxis", "(ddu)", (0.0, -300.0, 0))
    time.sleep(.25)
    for _ in range(50):
        if any(name == label and node.get_action_iface() for name, _, node in s.nodes()):
            s.press(label)
            return
        s.remote_call("NotifyPointerAxis", "(ddu)", (0.0, 80.0, 0))
        time.sleep(.15)
    s.capture(s.profile / "missing-control.png")
    raise RuntimeError("Could not find control " + label + ": " + repr([(n, r) for n, r, _ in s.nodes() if n]))


try:
    s.prepare()
    ready_fixture()
    palette = s.profile / "config/omarchy/current/theme/colors.toml"
    palette.parent.mkdir(parents=True, exist_ok=True)
    palette.write_text('accent = "#e49a62"\nbackground = "#241914"\nforeground = "#f4e6d3"\n')
    theme = s.profile / "config/player/theme.json"
    if theme.exists():
        saved = json.loads(theme.read_text())
        saved.update(tintArtwork=False, tintStrength=100, tintEverywhere=True, mode="dark", matchOmarchy=False)
        theme.write_text(json.dumps(saved))
    p = start_app(1280, 800)
    s.find("Patina Player", "frame", timeout=45)
    if any(name == "Connect a server" for name, _, _ in s.nodes()):
        onboard()
    else:
        s.find("Jump", timeout=30)
    play_cover()
    s.press("Pause")
    node = next(node for name, role, node in s.nodes() if role == "list item" and (name == "Albums" or name.startswith("Albums · ")))
    assert node.get_action_iface().do_action(0)
    time.sleep(2)
    screenshot("albums-off", 1280, 800)
    s.press("Open Now Playing")
    s.find("Back to library")
    time.sleep(1)
    screenshot("player-off", 1280, 800)
    s.press("Back to library")
    s.press("Settings")
    s.find("Theme mode")
    s.press("Dark")
    # The artwork group is below the colour controls; AT-SPI exposes offscreen controls.
    lower("Tint artwork to theme")
    time.sleep(1)
    settings = json.loads((s.profile / "config/player/theme.json").read_text())
    assert settings["tintArtwork"] and settings["tintStrength"] == 100, settings
    s.remote_call("NotifyPointerAxis", "(ddu)", (0.0, 240.0, 0))
    time.sleep(.3)
    screenshot("settings", 1280, 800)
    s.key(0xFFE1, True); s.key(0xFFE1, False)
    time.sleep(.2)
    slider = s.find("Artwork tint strength", "slider")
    assert slider.get_component_iface().grab_focus()
    time.sleep(.2)
    for key, expected in [(0xFF50, 0), (0xFF57, 100)]:
        s.key(key, True); s.key(key, False)
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline and json.loads((s.profile / "config/player/theme.json").read_text())["tintStrength"] != expected:
            time.sleep(.1)
        assert json.loads((s.profile / "config/player/theme.json").read_text())["tintStrength"] == expected
    s.press("Back")
    time.sleep(1)
    screenshot("albums-dark", 1280, 800)
    s.press("Open Now Playing")
    s.find("Back to library")
    time.sleep(1)
    screenshot("player-dark", 1280, 800)
    s.press("Back to library")
    s.press("Settings")
    s.press("Light")
    s.press("Back")
    time.sleep(1)
    screenshot("albums-light", 1280, 800)
    s.press("Open Now Playing")
    s.find("Back to library")
    time.sleep(1)
    screenshot("player-light", 1280, 800)
    s.press("Back to library")
    s.press("Settings")
    lower("Grids and lists only")
    time.sleep(.5)
    assert not json.loads((s.profile / "config/player/theme.json").read_text())["tintEverywhere"]
    s.press("Back")
    s.press("Open Now Playing")
    s.find("Back to library")
    time.sleep(1)
    screenshot("player-grids-only", 1280, 800)
    from PIL import ImageChops
    before = Image.open(OUT / "tint/player-off-1280x800.png").convert("RGB").crop((940,115,1185,365))
    after = Image.open(OUT / "tint/player-grids-only-1280x800.png").convert("RGB").crop((940,115,1185,365))
    assert ImageChops.difference(before, after).getbbox() is None, "grids-only changed the player cover"
    s.press("Back to library")
    s.press("Settings")
    lower("Tint artwork to theme")
    assert not json.loads((s.profile / "config/player/theme.json").read_text())["tintArtwork"]
    s.press("Back")
    time.sleep(1)
    screenshot("albums-restored", 1280, 800)
    original = Image.open(OUT / "tint/albums-off-1280x800.png").convert("RGB").crop((270,160,440,330))
    restored = Image.open(OUT / "tint/albums-restored-1280x800.png").convert("RGB").crop((270,160,440,330))
    assert ImageChops.difference(original, restored).getbbox() is None, "disabling tint did not restore the cover"
    s.press("Settings")
    s.remote_call("NotifyPointerMotionRelative", "(dd)", (-10000.0, -10000.0))
    s.remote_call("NotifyPointerMotionRelative", "(dd)", (650.0, 450.0))
    for _ in range(8):
        s.remote_call("NotifyPointerAxis", "(ddu)", (0.0, -250.0, 0))
        time.sleep(.1)
    s.press("Dark")
    s.press("Match Omarchy theme")
    lower("Tint artwork to theme")
    lower("Everywhere")
    settings = json.loads((s.profile / "config/player/theme.json").read_text())
    assert settings["matchOmarchy"] and settings["tintArtwork"] and settings["tintEverywhere"], settings
    s.press("Back")
    time.sleep(1)
    screenshot("albums-omarchy", 1280, 800)
    palette.write_text('accent = "#4fa48c"\nbackground = "#101b18"\nforeground = "#d9f3e9"\n')
    log = s.profile / "app-1280.log"
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline and 'seed="#4fa48c"' not in log.read_text():
        time.sleep(.1)
    assert 'seed="#4fa48c"' in log.read_text(), "Omarchy theme update was not observed"
    time.sleep(1)
    screenshot("albums-omarchy-changed", 1280, 800)
    warm = Image.open(OUT / "tint/albums-omarchy-1280x800.png").convert("RGB").crop((270,160,440,330))
    cool = Image.open(OUT / "tint/albums-omarchy-changed-1280x800.png").convert("RGB").crop((270,160,440,330))
    assert ImageChops.difference(warm, cool).getbbox() is not None, "visible covers did not retint"
    s.press("Open Now Playing")
    s.find("Back to library")
    time.sleep(1)
    screenshot("player-omarchy", 1280, 800)
    print("PASS settings, slider, true-colour scope, Material and Omarchy screenshots", flush=True)
finally:
    s.close()

#!/usr/bin/python3
"""Play a tagged cover on a private audio sink, switch theme in Settings and capture Home."""

import json
import os
import sys
import time
import urllib.request
import urllib.error
from PIL import Image
from session import Session, ROOT, OUT, GLib

s = Session(os.environ.get("PP_PROOF_PROFILE", "screens"))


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
    path = OUT / f"{name}-{w}x{h}.png"
    stage = s.profile / "window.png"
    s.capture(stage)
    # Mutter RecordWindow places the unscaled window at (0,0) on the monitor-sized stream.
    with Image.open(stage) as img:
        assert img.width >= w and img.height >= h
        img.crop((0, 0, w, h)).save(path)
    print(path.name, flush=True)


try:
    s.prepare()
    ready_fixture()
    for w, h in [(1280, 800), (1744, 921)]:
        p = start_app(w, h)
        s.find("Patina Player", "frame")
        if any(name == "Connect a server" for name, _, _ in s.nodes()):
            onboard()
        else:
            s.find("Jump", timeout=15)
        time.sleep(0.7)
        play_cover()
        log = s.profile / f"app-{w}.log"
        end = time.monotonic() + 15
        while "from_cover=true" not in log.read_text() and time.monotonic() < end:
            time.sleep(0.1)
        assert "from_cover=true" in log.read_text(), log.read_text()[-800:]
        print(
            "Playing Night Lines, "
            + [x for x in log.read_text().splitlines() if "from_cover=true" in x][-1],
            flush=True,
        )
        (props,) = s.bus.call_sync(
            "org.mpris.MediaPlayer2.PatinaPlayer",
            "/org/mpris/MediaPlayer2",
            "org.freedesktop.DBus.Properties",
            "GetAll",
            GLib.Variant("(s)", ("org.mpris.MediaPlayer2.Player",)),
            None,
            0,
            5000,
            None,
        ).unpack()
        metadata = f"{props['PlaybackStatus']} | {props['Metadata'].get('xesam:artist')} | {props['Metadata'].get('xesam:title')}"
        assert "Night Lines" in metadata and "Playing" in metadata, metadata
        print("MPRIS:", metadata, flush=True)
        if w == 1744:
            s.press("Toggle queue")
        for mode in ["Light", "Dark", "Black"]:
            s.press("Settings")
            s.find("Theme mode")
            s.press(mode)
            time.sleep(0.55)
            s.press("Back")
            s.find("Jump")
            time.sleep(0.3)
            screenshot(mode.lower(), w, h)
        if w == 1744:
            s.press("Close queue")
            first = (
                [x for x in log.read_text().splitlines() if "from_cover=true" in x][-1]
                .split("seed=")[1]
                .split()[0]
            )
            play_cover("Ochre Studies")
            time.sleep(1)
            second = (
                [x for x in log.read_text().splitlines() if "from_cover=true" in x][-1]
                .split("seed=")[1]
                .split()[0]
            )
            assert first != second, (first, second)
            print("Second playing cover switched seed", first, "→", second, flush=True)
        s.press("close")
        p.wait(8)
finally:
    s.close()

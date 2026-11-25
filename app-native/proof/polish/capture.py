"""Capture the running native binary through the private Mutter/AT-SPI session.

Run via app/proof/tools/headless.sh. A fresh profile signs into dev Navidrome.
Reusing that profile between builds keeps the comparison on the same records.
"""

import argparse
import hashlib
import json
import sqlite3
import sys
import subprocess
import time
from pathlib import Path
from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parent), str(HERE.parent / "browse")]
import run as browse
from session import Session, ROOT

parser = argparse.ArgumentParser()
parser.add_argument("stage", choices=["before", "after"])
parser.add_argument("binary", type=Path)
parser.add_argument("--size", choices=["1280x800", "1744x921"], required=True)
parser.add_argument("--profile", default="polish-library")
parser.add_argument("--mode", nargs="+", default=["light", "dark", "black"])
parser.add_argument("--group", nargs="+", default=["browse", "settings", "player"])
args = parser.parse_args()
s = Session(args.profile)
s.env["PATINA_BUTTON_LAYOUT"] = ":minimize,maximize,close"
config = Path(s.env["PATINA_CONFIG_DIR"])
w, h = map(int, args.size.split("x"))
out = HERE / args.stage
out.mkdir(exist_ok=True)


def shot(page, mode, mini=False):
    frame = s.find("Patina Player", "frame")
    rect = frame.get_component_iface().get_extents(0)
    if not mini and (rect.width, rect.height) != (w, h):
        s.press("maximize")
    for _ in range(80):
        rect = frame.get_component_iface().get_extents(0)
        if (
            mini and ((rect.width, rect.height) == (400, 160) or args.stage == "before")
        ) or (not mini and (rect.width, rect.height) == (w, h)):
            break
        time.sleep(0.1)
    else:
        raise RuntimeError((page, rect.width, rect.height))
    stage = s.profile / "capture.png"
    for attempt in range(3):
        try:
            s.capture(stage)
            break
        except (RuntimeError, subprocess.TimeoutExpired, subprocess.CalledProcessError):
            if attempt == 2:
                raise
            time.sleep(0.3)
    path = out / f"{page}-{mode}-{args.size}.webp"
    with Image.open(stage) as im:
        crop = im.crop((0, 0, rect.width, rect.height))
        crop.save(path, quality=92, method=2)
        if page == "home":
            crop.crop((0, rect.height - 72, rect.width, rect.height)).save(
                out / f"transport-{mode}-{args.size}.webp", quality=94
            )
    print(path.name, flush=True)


def open_app(mode):
    config.mkdir(exist_ok=True)
    (config / "window.json").write_text(
        json.dumps(
            dict(
                width=w,
                height=h,
                maximised=False,
                x=None,
                y=None,
                sidebar_width=232,
                queue_width=320,
            )
        )
    )
    theme = config / "theme.json"
    values = json.loads(theme.read_text()) if theme.exists() else {}
    values.update(mode=mode, source="custom", nowPlaying="disabled")
    theme.write_text(json.dumps(values))
    return s.start([args.binary.resolve()], "matrix")


def seed():
    with sqlite3.connect(config / "library.sqlite") as db:
        assert db.execute("select address from servers").fetchall() in [
            [(browse.SERVER,)],
            [(browse.SERVER + "/",)],
        ]
    ids = browse.fixture(s, config)
    with sqlite3.connect(config / "library.sqlite") as db:
        account, album, cover = db.execute(
            "select server,id,cover from items where kind='album' and title='The Sine Suite'"
        ).fetchone()
        # Preserve server art whenever available. Synthetic albums have no album/track tags.
        if cover and cover.startswith("browse-proof-cover-"):
            art = (ROOT / "app/src/lib/api/mock/covers/vespertine.png").read_bytes()
            for size in (32, 48, 64, 96, 128, 144, 192, 256, 320, 1024):
                key = hashlib.sha256(
                    b"thumbnail-v1"
                    + account.encode()
                    + size.to_bytes(4, "big")
                    + cover.encode()
                ).hexdigest()
                (config / "cache/covers" / key).write_bytes(art)
    browse.queue_checkpoint(config, ids)


def onboarding(mode):
    s.find("Get started", timeout=60)
    shot("welcome", mode)
    s.press("Get started")
    s.find("Server address", "entry", timeout=20)
    s.fill("Server address", browse.SERVER)
    s.fill("Username", "admin")
    shot("connect", mode)
    s.fill("Password or API key", "patina-dev-only")
    s.press("Allow plain HTTP")
    s.press("Test connection")
    browse.one(s, lambda n, _: "extensions" in n, "connection test")
    s.press("Connect")
    s.find("Sync your library")
    shot("sync", mode)
    s.press(
        browse.one(
            s, lambda n, r: r == "button" and n.startswith("Continue"), "continue"
        )[0]
    )
    s.find("Open Home")
    shot("personalise", mode)


def overlays(mode):
    browse.go(s, "Home")
    server = browse.one(
        s, lambda n, r: r == "button" and "127.0.0.1:4533" in n, "server switcher"
    )[0]
    s.press(server)
    s.find("Server settings")
    shot("server-popover", mode)
    browse.tap(s, browse.ESC)
    browse.go(s, "Albums")
    s.find("Filter albums", "entry")
    s.fill("Filter albums", "no album named zzpolish")
    s.find("No albums match")
    shot("no-results", mode)
    s.press("Clear filters")
    name, _, tile = browse.one(
        s, lambda n, r: r == "button" and n.startswith(browse.ALBUM), "album tile"
    )
    assert tile.get_component_iface().grab_focus()
    s.chord(0xFFE1, 0xFFC7)
    s.find("Play next")
    shot("context-menu", mode)
    browse.tap(s, browse.ESC)
    s.press("Settings")
    s.press("General")
    s.find("Clear cache…")
    s.press("Clear cache…")
    s.find("Keep")
    shot("confirm", mode)
    s.press("Keep")
    browse.go(s, "Home")


def settings(mode):
    s.press("Settings")
    for tab, visible in [
        ("Appearance", "Theme mode"),
        ("General", "Start-up"),
        ("Server", "Server write permissions"),
        ("Playback", "Play through"),
        ("Now Playing", "Progress bars"),
        ("Shortcuts", "Navigation"),
        ("Styles", "Import style"),
        ("About", "Report a problem"),
    ]:
        if tab != "Appearance":
            s.press(tab)
        s.find(visible)
        shot("settings-" + tab.lower().replace(" ", "-"), mode)
    s.press("Copy diagnostics")
    s.find("Dismiss")
    shot("toast", mode)
    s.press("Dismiss")
    browse.tap(s, 0xFFE1)
    for code, down in [
        (29, True),
        (42, True),
        (32, True),
        (32, False),
        (42, False),
        (29, False),
    ]:
        s.remote_call("NotifyKeyboardKeycode", "(ub)", (code, down))
        time.sleep(0.05)
    s.find("Hide developer overlay")
    shot("overlay", mode)
    s.press("Hide developer overlay")
    browse.go(s, "Home")


def player(mode):
    s.press("Open Now Playing")
    s.find("Back to library")
    s.find("About The Sine Suite")
    shot("now-playing", mode)
    quality = browse.one(
        s,
        lambda n, r: (
            r in ("button", "toggle button") and n.startswith("Stream quality:")
        ),
        "stream chip",
    )[0]
    browse.tap(s, 0xFFE1)
    for label, ready, page in [
        (quality, "Stream quality", "quality"),
        ("About The Sine Suite", "Open album", "info-album"),
        ("About Patina Test Ensemble", "Open artist", "info-artist"),
    ]:
        node = s.find(label)
        assert node.get_component_iface().grab_focus()
        time.sleep(0.2)
        browse.tap(s, 0xFF0D)
        try:
            s.find(ready, timeout=3)
        except RuntimeError:
            s.press(label)
            s.find(ready)
        shot(page, mode)
        browse.tap(s, browse.ESC)
    s.press("Show lyrics")
    s.find("Lyrics layout")
    shot("lyrics-split", mode)
    assert s.find("Lyrics layout").get_component_iface().grab_focus()
    browse.tap(s, 0xFF53)
    time.sleep(0.3)
    shot("lyrics-immersive", mode)
    browse.tap(s, 0xFF51)
    s.press("Hide lyrics")
    mini(mode)
    s.press("Back to library")


def mini(mode):
    s.press("Open mini player")
    s.find("Return to main window")
    time.sleep(0.55)
    shot("mini", mode, True)
    s.press("Return to main window")
    s.find("Back to library")


try:
    s.prepare()
    if args.group == ["onboarding"]:
        p = open_app(args.mode[0])
        onboarding(args.mode[0])
    else:
        if not (config / "library.sqlite").is_file():
            p = open_app("dark")
            s.find("Get started", timeout=60)
            browse.sign_in(s)
            browse.one(
                s,
                lambda n, r: (
                    r == "list item"
                    and n.startswith("Tracks · ")
                    and int(n.rsplit(" ", 1)[-1].replace(",", "")) >= 100000
                ),
                "full dev sync",
                1200,
            )
            s.press("close")
            p.wait(15)
        seed()
        p = open_app(args.mode[0])
        s.find("Jump", timeout=40)
        for button in ("minimize", "maximize", "close"):
            s.find(button, "button")
        for _ in range(1200):
            if "library sync complete" in (s.profile / "matrix.log").read_text():
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("The development mirror did not finish its startup sync")
        seed()
        for mode in args.mode:
            browse.set_theme(s, mode.title())
            if "browse" in args.group:

                def capture(_, destination, width, height):
                    shot(destination.name.split("-" + mode + "-")[0], mode)

                browse.capture = capture
                browse.evidence(s, out, mode.title(), w, h)
            if "overlays" in args.group:
                overlays(mode)
            if "settings" in args.group:
                settings(mode)
            if "player" in args.group:
                player(mode)
            if "mini" in args.group:
                s.press("Open Now Playing")
                s.find("Back to library")
                mini(mode)
                s.press("Back to library")
        s.press("close")
        p.wait(15)
except Exception:
    s.capture(s.profile / "failure.png")
    raise
finally:
    s.close()

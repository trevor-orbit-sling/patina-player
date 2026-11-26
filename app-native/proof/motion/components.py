"""Capture each component motion in the real app with the local queue active."""

import argparse
import hashlib
import os
import sqlite3
import sys
import time
from pathlib import Path

from frames import monitor_refresh, record, strip
from now_playing import close as close_player, open_from_transport, quiet_a11y, reduced_motion, select_theme, tap

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from input_fuzz import sidebar
from interactions import Atspi, BUTTON_ROLES, SERVER, Session, TRACK, Walk, prepare_queue, until


def ensure_album_cover(config):
    with sqlite3.connect(config / "library.sqlite") as db:
        account, album = db.execute(
            "SELECT server,id FROM items WHERE kind='album' AND title='The Sine Suite'"
        ).fetchone()
        cover = "motion-proof-album-cover"
        db.execute("UPDATE items SET cover=? WHERE server=? AND id=? AND kind='album'", (cover, account, album))
    image = (HERE.parents[2] / "app/src/lib/api/mock/covers/plantasia.png").read_bytes()
    for size in (96, 144, 192, 256, 320, 512, 640, 1024):
        digest = hashlib.sha256(b"thumbnail-v1" + account.encode() + size.to_bytes(4, "big") + cover.encode())
        (config / "cache/covers" / digest.hexdigest()).write_bytes(image)


def crop(rect, margin):
    return (
        max(0, rect.x - margin), max(0, rect.y - margin),
        rect.x + rect.width + margin, rect.y + rect.height + margin,
    )


def point_at(walk, node):
    walk.point(*walk.coordinates(node))
    time.sleep(0.16)


def frames(walk, path, trigger, box=None, times=(-12, 28, 66, 118, 176, 255), tail=0.52):
    before = os.getloadavg()[0]
    samples = record(walk.session, trigger, tail)
    after = os.getloadavg()[0]
    settled_at = samples[-1][0]
    late_sample = max(times[-2], settled_at - (times[-1] - times[-2]))
    strip(samples, path, (*times[:-2], late_sample, settled_at), box)
    print(f"{path.name}: {len(samples)} original frames, one-minute load {before:.2f}–{after:.2f}", flush=True)


def exercise(walk, output, mode):
    def capture(name, trigger, box=None, times=(-12, 28, 66, 118, 176, 255)):
        frames(walk, output / f"{name}-{mode}.webp", trigger, box, times)

    window_width = walk.dimensions()[0]
    sidebar(walk, "Albums")
    if not walk.node("Grid", ("radio button",)).get_state_set().contains(Atspi.StateType.CHECKED):
        walk.click("Grid", ("radio button",))
    walk.fill("Filter albums", "The Sine Suite")
    album = walk.node(lambda label: label.startswith("The Sine Suite ·"), ("button",))
    r = walk.rect(album)
    walk.point(r.x + r.width + 20, r.y + 20)
    x, y = walk.position
    capture("tile-hover", lambda: walk.input(f"move {r.x + r.width / 2 - x} {r.y + 30 - y}"), crop(r, 14))

    walk.point(r.x + r.width / 2, r.y + 30)
    capture("album-glide", lambda: tap(walk), times=(-12, 35, 78, 126, 186, 280))
    walk.node("Play album")
    walk.click("Back")
    walk.fill("Filter albums", "The Sine Suite")
    point_at(walk, walk.node(lambda label: label.startswith("The Sine Suite ·"), ("button",)))

    def context():
        walk.input("down 273")
        time.sleep(0.020)
        walk.input("up 273")

    capture("context-menu", context)
    walk.node("Play now")
    walk.key(1)
    sidebar(walk, "Home")
    walk.playback(True)
    play = walk.node("Pause", ("button",), region=lambda r: r.y > 700)
    point_at(walk, play)

    def press():
        walk.input("down 272")
        time.sleep(0.145)
        walk.input("up 272")

    capture("press", press, crop(walk.rect(play), 9))
    until(lambda: walk.mpris("PlaybackStatus") == "Paused", "Press did not pause playback")
    play = walk.node("Play", ("button",), region=lambda r: r.y > 700)
    point_at(walk, play)
    capture("play-pause", lambda: tap(walk), crop(walk.rect(play), 9))
    until(lambda: walk.mpris("PlaybackStatus") == "Playing", "Play click did not resume playback")

    point_at(walk, walk.node("Toggle queue", ("button",)))
    capture("queue", lambda: tap(walk), (window_width - 340, 0, window_width, 430),
            (-12, 65, 115, 165, 210, 330))
    walk.node("Close queue")
    walk.click("Close queue")

    quality = walk.node(
        lambda label: label.startswith("Stream quality:"), BUTTON_ROLES, region=lambda r: r.y > 700
    )
    point_at(walk, quality)
    capture("popover", lambda: tap(walk), times=(-12, 65, 115, 165, 215, 330))
    walk.node("Close stream quality")
    walk.key(1)

    open_from_transport(walk)
    def favourite_button():
        return walk.node(lambda n: n in ("Add to favourites", "Remove from favourites"), BUTTON_ROLES)

    label = favourite_button().get_name()
    initially_favourite = label == "Remove from favourites"
    if initially_favourite:
        walk.click("Remove from favourites")
        walk.node("Add to favourites")
    try:
        heart = walk.node("Add to favourites", BUTTON_ROLES)
        point_at(walk, heart)
        capture("heart", lambda: tap(walk), crop(walk.rect(heart), 8), (-12, 45, 90, 138, 185, 280))
        walk.node("Remove from favourites")
    finally:
        current = favourite_button().get_name()
        if (current == "Remove from favourites") != initially_favourite:
            walk.click(current)
    close_player(walk)

    sidebar(walk, "Settings")
    walk.click("About", ("page tab", "tab"))
    copy = walk.node("Copy diagnostics", ("button",))
    point_at(walk, copy)
    capture("toast", lambda: tap(walk), (window_width // 2 - 310, 680, window_width // 2 + 310, 880))
    walk.node("Diagnostics copied.")
    walk.click("Dismiss")
    sidebar(walk, "Home")
    assert walk.mpris("PlaybackStatus") == "Playing"


def main():
    quiet_a11y()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--replay", required=True, help="Re-use a private local-Navidrome proof profile")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    session = Session(args.replay)
    config = session.profile / "config/player"
    with sqlite3.connect(config / "library.sqlite") as db:
        assert {row[0].rstrip("/") for row in db.execute("SELECT address FROM servers")} == {SERVER}
    session.env["GSETTINGS_BACKEND"] = "keyfile"
    try:
        session.prepare()
        walk = Walk(session, args.binary.resolve())
        walk.start()
        prepare_queue(walk, config, size=(1744, 921), replay=True)
        walk.app.terminate()
        walk.app.wait(15)
        ensure_album_cover(config)
        reduced_motion(session, False)
        walk.start()
        walk.playing(TRACK + "1")
        walk.loop_mode("Track")
        print(f"Private virtual monitor {monitor_refresh(session)} Hz", flush=True)
        for mode in ("light", "dark", "reduced"):
            if mode == "reduced":
                reduced_motion(session, True)
            else:
                select_theme(walk, mode.capitalize())
            exercise(walk, args.output, mode)
    finally:
        session.close()


if __name__ == "__main__":
    main()

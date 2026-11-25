#!/usr/bin/python3
"""Capture one keyboard focus point for each native browse route."""

import os
import time
from interaction import keys, waits_until
from run import (
    ALBUM,
    ARTIST,
    GENRE,
    PLAYLIST,
    ROOT,
    Session,
    capture,
    filter_and_press,
    fixture,
    go,
    one,
    queue_checkpoint,
    settled,
    window,
)
from gi.repository import Atspi


def focused(session, label, role=None):
    widget = session.find(label, role, timeout=20)
    assert widget.get_component_iface().grab_focus(), label
    if widget.get_role_name() in ("entry", "list", "list box", "table"):
        waits_until(
            lambda: widget.get_state_set().contains(Atspi.StateType.FOCUSED),
            f"Focus did not reach {label}",
        )
    else:
        time.sleep(0.18)
    return widget


def main():
    s = Session(os.environ.get("PP_BROWSE_PROFILE", "n5-browse"))
    profile = s.profile / "config/player"
    out = ROOT / "target/native-proof/n5-browse-results/screens"
    try:
        s.prepare()
        ids = fixture(s, profile)
        queue_checkpoint(profile, ids)
        p = window(s, 1280, 800)
        s.find("Jump")
        settled(s, 1280, 90)
        fixture(s, profile)
        go(s, "Albums")
        go(s, "Home")
        keys(s, 42)
        tile, _, _ = one(
            s, lambda n, r: n.startswith(ALBUM) and r == "button", "Home album"
        )
        focused(s, tile, "button")
        capture(s, out / "home-keyboard.png", 1280, 800)
        keys(s, 28)
        s.find("Play album")
        focused(s, "Play album", "button")
        capture(s, out / "album-keyboard.png", 1280, 800)
        for title in (
            "Albums",
            "Artists",
            "Album artists",
            "Genres",
            "Tracks",
            "Playlists",
        ):
            go(s, title)
            field = "Filter " + title.lower()
            focused(s, field, "entry")
            keys(s, 15)
            capture(
                s, out / (title.lower().replace(" ", "-") + "-keyboard.png"), 1280, 800
            )
        for owner, field, row, label, basename in (
            ("Artists", "Filter artists", ARTIST, "Artist information", "artist"),
            ("Genres", "Filter genres", GENRE, "Filter albums", "genre"),
            ("Playlists", "Filter playlists", PLAYLIST, "Play playlist", "playlist"),
        ):
            go(s, owner)
            filter_and_press(s, field, "Proof", row)
            focused(s, label)
            capture(s, out / (basename + "-keyboard.png"), 1280, 800)
        s.press("Toggle queue")
        s.find("Next up")
        focused(s, "Queue tracks", "list box")
        keys(s, 108)
        capture(s, out / "queue-keyboard.png", 1280, 800)
        keys(s, 1)
        s.press("close")
        p.wait(15)
        print(
            "Captured catalogue, detail, track, queue and Home focus walks", flush=True
        )
    finally:
        s.close()


if __name__ == "__main__":
    main()

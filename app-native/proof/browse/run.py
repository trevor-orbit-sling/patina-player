#!/usr/bin/python3
"""Exercise the native browse routes in the private Mutter session."""

import hashlib
import json
import os
import sqlite3
import sys
import time
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from session import ROOT, Session

SIZE = [(1280, 800), (1744, 921)]
SERVER = "http://127.0.0.1:4533"
LONG = (
    "Proof 東京の夜 🎧 "
    + "A very long title with several movements and alternate versions " * 4
)
ALBUM = LONG + "Album"
ARTIST = LONG + "Artist"
GENRE = LONG + "Genre"
PLAYLIST = LONG + "Playlist"
TRACK = LONG + "Track"
ESC = 0xFF1B


def window(session, w, h, diagnostic=False):
    config = session.profile / "config/player"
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
    if diagnostic:
        session.env["WAYLAND_DEBUG"] = "1"
    p = session.start([ROOT / "target/debug/patina-player-native"], f"browse-{w}")
    session.find("Patina Player", "frame", timeout=30)
    return p


def one(session, predicate, label, timeout=10):
    stop = time.monotonic() + timeout
    while time.monotonic() < stop:
        latest = [(name, role, node) for name, role, node in session.nodes() if name]
        for item in latest:
            if predicate(*item[:2]):
                return item
        time.sleep(0.08)
    raise RuntimeError(
        f"Missing {label}: {[(name, role) for name, role, _ in latest][:90]}"
    )


def tap(session, sym):
    session.key(sym, True)
    session.key(sym, False)
    time.sleep(0.12)


def go(session, name):
    matches = lambda n, r: (
        r == "list item" and (n == name or n.startswith(name + " · "))
    )
    for _ in range(4):
        _, _, node = one(session, matches, name)
        try:
            action = node.get_action_iface()
            if action and action.do_action(0):
                time.sleep(0.2)
                return
        except Exception:
            time.sleep(0.15)
    raise RuntimeError(f"Could not open {name}")


def sign_in(session):
    session.press("Connect a server")
    session.fill("Server address", SERVER)
    session.fill("Username", "admin")
    session.fill("Password or API key", "patina-dev-only")
    session.press("Allow plain HTTP")
    session.press("Test connection")
    one(session, lambda n, _: "extensions" in n, "Navidrome connection")
    session.press("Connect")
    session.find("Sync your library")
    label, _, _ = one(
        session,
        lambda n, r: r == "button" and n.startswith("Continue"),
        "continue while syncing",
    )
    session.press(label)
    session.find("Make Patina yours")
    session.press("Open Home")
    session.find("Jump")
    print("Onboarded against isolated profile and local Navidrome", flush=True)


def fixture(session, profile):
    """Extend the already-synced private mirror for edge cases and predictable covers."""
    path = profile / "library.sqlite"
    with sqlite3.connect(path) as db:
        account, address = db.execute("SELECT id,address FROM servers").fetchone()
        assert address.rstrip("/") == SERVER
        counts = dict(db.execute("SELECT kind,count(*) FROM items GROUP BY kind"))
        assert counts["album"] >= 8000 and counts["track"] >= 100000, counts
        print("Real dev mirror", counts, flush=True)
        real = db.execute(
            "SELECT id, data FROM items WHERE kind='track' AND title LIKE 'Continuous Sine Part %' ORDER BY title"
        ).fetchall()
        assert len(real) == 3, real
        if not db.execute(
            "SELECT 1 FROM items WHERE id='browse-proof-album'"
        ).fetchone():
            ids = {
                k: f"browse-proof-{k}"
                for k in ("album", "artist", "genre", "playlist", "track")
            }

            def insert(kind, title, **attrs):
                data = {
                    "id": ids[kind],
                    "name": title,
                    "title": title,
                    **attrs.pop("data", {}),
                }
                values = dict(
                    server=account,
                    kind=kind,
                    id=ids[kind],
                    title=title,
                    folded=title.lower(),
                    cjk="東 京 の 夜 東京 京の の夜",
                    revision=bytes(32),
                    data=json.dumps(data, ensure_ascii=False),
                    **attrs,
                )
                return db.execute(
                    f"INSERT INTO items ({','.join(values)}) VALUES ({','.join('?' for _ in values)})",
                    tuple(values.values()),
                ).lastrowid

            insert("genre", GENRE, data={"albumCount": 1, "songCount": 1})
            insert(
                "artist", ARTIST, cover="browse-proof-cover-0", data={"albumCount": 1}
            )
            a = insert(
                "album",
                ALBUM,
                artist=ARTIST,
                genre=GENRE,
                cover="browse-proof-cover-1",
                duration=183,
                created="2090-01-01T00:00:00Z",
                played="2026-11-24T00:00:00Z",
                starred="2026-11-24T00:00:00Z",
                data={
                    "artistId": ids["artist"],
                    "genre": GENRE,
                    "year": 2025,
                    "songCount": 1,
                },
            )
            raw = json.loads(real[0][1])
            raw.update(
                id=ids["track"],
                title=TRACK,
                artist=ARTIST,
                artistId=ids["artist"],
                album=ALBUM,
                albumId=ids["album"],
                suffix="flac",
                track=1,
            )
            t = insert(
                "track",
                TRACK,
                artist=ARTIST,
                album=ALBUM,
                genre=GENRE,
                parent=ids["album"],
                cover="browse-proof-cover-1",
                duration=183,
                number=1,
                disc=1,
                data=raw,
            )
            p = insert("playlist", PLAYLIST, duration=201, data={"songCount": 4})
            db.executemany(
                "INSERT INTO credits(item,role,artist_id) VALUES(?,?,?)",
                [(a, "album", ids["artist"]), (t, "track", ids["artist"])],
            )
            db.executemany(
                "INSERT INTO item_genres(item,genre) VALUES(?,?)",
                [(a, ids["genre"]), (t, ids["genre"])],
            )
            db.executemany(
                "INSERT INTO playlist_entries(playlist,position,track_id) VALUES(?,?,?)",
                [
                    (p, i, id)
                    for i, id in enumerate([ids["track"], *[r[0] for r in real]])
                ],
            )
            db.execute(
                "UPDATE items SET cover = 'browse-proof-cover-' || (rowid % 18) WHERE kind = 'album' AND cover IS NULL"
            )
        db.execute(
            "UPDATE items SET revision = zeroblob(32) WHERE id LIKE 'browse-proof-%' AND revision IS NULL"
        )
        assets = sorted((ROOT / "app/src/lib/api/mock/covers").glob("*.png"))[:18]
        assert len(assets) == 18
        art = profile / "cache/covers"
        art.mkdir(parents=True, exist_ok=True)
        for i, image in enumerate(assets):
            with Image.open(image) as source:
                for size in [32, 48, 64, 96, 128, 160, 192, 224, 256, 288, 320]:
                    key = hashlib.sha256(
                        b"thumbnail-v1"
                        + account.encode()
                        + size.to_bytes(4, "big")
                        + f"browse-proof-cover-{i}".encode()
                    ).hexdigest()
                    if not (art / key).is_file():
                        square = source.copy()
                        square.thumbnail((size, size))
                        square.save(art / key, format="PNG")
    return [row[0] for row in real]


def settled(session, width, timeout=40):
    log = session.profile / f"browse-{width}.log"
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        text = log.read_text(errors="replace")
        if "library sync complete" in text:
            time.sleep(0.65)
            return
        if "library sync failed" in text:
            raise RuntimeError(text[-1800:])
        time.sleep(0.15)
    raise RuntimeError("The startup sync did not settle before the proof")


def queue_checkpoint(profile, ids):
    path = profile / "views.json"
    views = json.loads(path.read_text()) if path.exists() else {}
    views["session.queue"] = {"ids": ids, "index": 0, "positionSecs": 0}
    path.write_text(json.dumps(views))


def set_theme(session, mode):
    session.press("Settings")
    session.find("Theme mode")
    session.press(mode)
    time.sleep(0.35)
    go(session, "Home")


def capture(session, destination, w, h):
    rect = session.find("Patina Player", "frame").get_component_iface().get_extents(0)
    assert (rect.width, rect.height) == (w, h), (rect.width, rect.height, w, h)
    destination.parent.mkdir(exist_ok=True, parents=True)
    stage = session.profile / "capture.png"
    session.capture(stage)
    with Image.open(stage) as image:
        image.crop((0, 0, w, h)).save(destination)
    print(f"Screenshot {destination.relative_to(ROOT)}", flush=True)


def filter_and_press(session, label, text, title):
    session.fill(label, text)
    row, _, _ = one(
        session,
        lambda n, r: n.startswith(title) and r in ("button", "list item"),
        title,
    )
    session.press(row)


def evidence(session, out, mode, w, h):
    def shot(page):
        capture(session, out / f"{page}-{mode.lower()}-{w}x{h}.png", w, h)

    set_theme(session, mode)
    session.find("Recently added", timeout=20)
    shot("home")
    go(session, "Albums")
    one(
        session,
        lambda n, r: n.startswith("8,00") and n.endswith("albums"),
        "full album count",
    )
    shot("albums")
    filter_and_press(session, "Filter albums", "Proof", ALBUM)
    session.find("Play album")
    one(session, lambda n, r: n.startswith(TRACK) and r == "list item", "album tracks")
    shot("album")
    go(session, "Artists")
    one(session, lambda n, _: n.endswith("artists") and "," in n, "full artist count")
    shot("artists")
    filter_and_press(session, "Filter artists", "Proof", ARTIST)
    session.find("Artist information")
    one(session, lambda n, r: n.startswith(TRACK) and r == "list item", "artist tracks")
    shot("artist")
    go(session, "Album artists")
    one(
        session,
        lambda n, _: n.endswith("album artists") and "," in n,
        "full album artist count",
    )
    shot("album-artists")
    go(session, "Genres")
    one(
        session,
        lambda n, _: n == "Ambient" or n.startswith("Ambient · "),
        "Ambient genre",
    )
    shot("genres")
    filter_and_press(session, "Filter genres", "Proof", GENRE)
    session.find(GENRE, "label")
    shot("genre")
    go(session, "Tracks")
    one(
        session,
        lambda n, _: n.startswith("100,00") and n.endswith("tracks"),
        "full track count",
    )
    shot("tracks")
    go(session, "Playlists")
    one(
        session,
        lambda n, r: n.startswith(PLAYLIST) and r == "list item",
        "worst-case playlist",
    )
    shot("playlists")
    filter_and_press(session, "Filter playlists", "Proof", PLAYLIST)
    session.find("Play playlist")
    one(
        session,
        lambda n, r: n.startswith(TRACK) and r == "list item",
        "playlist tracks",
    )
    shot("playlist")
    session.ctrl_k()
    session.find("Jump search")
    session.type("Proof")
    session.find("Top hit")
    shot("jump")
    tap(session, ESC)
    session.press("Toggle queue")
    session.find("Now playing")
    session.find("Next up")
    shot("queue")
    session.press("Close queue")


def selection(session):
    from gi.repository import Atspi

    return [
        name
        for name, role, node in session.nodes()
        if role == "list item"
        and node.get_state_set().contains(Atspi.StateType.SELECTED)
    ]


def main():
    session = Session(os.environ.get("PP_BROWSE_PROFILE", "n5-browse"))
    profile = session.profile / "config/player"
    out = ROOT / "target/native-proof/n5-browse-results/screens"
    try:
        session.prepare()
        # Remove the old proof fixtures on the initial refresh. Older proof runs
        # may have left an unstamped fixture, which the sync reader rejects.
        existing = profile / "library.sqlite"
        if existing.exists():
            with sqlite3.connect(existing) as db:
                db.execute(
                    "UPDATE items SET revision = zeroblob(32) WHERE id LIKE 'browse-proof-%' AND revision IS NULL"
                )
        p = window(session, *SIZE[0])
        controls = [n for n, _, _ in session.nodes()]
        if "Connect a server" in controls:
            sign_in(session)
        else:
            session.find("Jump", timeout=30)
        one(
            session,
            lambda n, _: n == "Tracks · 100,006" or n == "Tracks · 100,007",
            "full dev sync",
            timeout=900,
        )
        settled(session, SIZE[0][0], timeout=120)
        session.press("close")
        p.wait(12)
        with sqlite3.connect(profile / "library.sqlite") as db:
            ids = [
                row[0]
                for row in db.execute(
                    "SELECT id FROM items WHERE kind='track' AND title LIKE 'Continuous Sine Part %' ORDER BY title"
                )
            ]
        sizes = (
            SIZE
            if not os.environ.get("PP_BROWSE_ONLY_SIZE")
            else [tuple(map(int, os.environ["PP_BROWSE_ONLY_SIZE"].split("x")))]
        )
        for w, h in sizes:
            queue_checkpoint(profile, ids)
            p = window(session, w, h)
            settled(session, w)
            fixture(session, profile)
            for mode in os.environ.get("PP_BROWSE_MODES", "Light,Dark,Black").split(
                ","
            ):
                evidence(session, out, mode, w, h)
            session.press("close")
            p.wait(15)
        print("Completed screenshot matrix", flush=True)
    finally:
        session.close()


if __name__ == "__main__":
    main()

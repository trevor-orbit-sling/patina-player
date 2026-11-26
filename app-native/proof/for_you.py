"""History fixture and real pointer/keyboard checks in the private dev mirror."""
import hashlib
import sqlite3
import subprocess
import time

from session import ROOT


def seed(w, config):
    assert config == w.session.profile / "config/player"
    with sqlite3.connect(config / "library.sqlite") as db:
        [(account, address)] = db.execute("SELECT id,address FROM servers")
        assert address.rstrip("/") == "http://127.0.0.1:4533"
        # Only this proof's mirror and account-scoped thumbnail cache are seeded.
        def track(title):
            return db.execute("SELECT id FROM items WHERE server=? AND kind='track' AND title=?",
                              (account, title)).fetchone()[0]
        db.execute("DELETE FROM play_history WHERE server=?", (account,))
        covers = sorted((ROOT / "app/src/lib/api/mock/covers").glob("*.png"))
        for index, (title, ago, count) in enumerate([
            ("Shared Voices", "-2 days", 12),
            ("Continuous Sine Part 1", "-1 day", 4),
            ("Café au lait", "-5 months", 3),
            ("東京の夜", "-1 year", 1),
        ]):
            song = track(title)
            cover = "for-you-track-" + song
            if title != "Continuous Sine Part 1":
                db.execute("UPDATE items SET cover=? WHERE server=? AND kind='track' AND id=?", (cover, account, song))
            key = hashlib.sha256(b"thumbnail-v1" + account.encode() + (48).to_bytes(4, "big") + cover.encode()).hexdigest()
            (config / "cache/covers" / key).write_bytes(covers[-index-1].read_bytes())
            db.execute("INSERT OR REPLACE INTO play_history VALUES(?,?,unixepoch('now',?),?)",
                       (account, song, ago, count))
        db.execute("INSERT OR REPLACE INTO patina_track_favourites VALUES(?,?,1)",
                   (account, track("Café au lait")))
        # Give the generated test albums distinct covers from the project's mock assets.
        albums = db.execute("""SELECT id,title,artist FROM items WHERE server=? AND kind='album'
            AND title LIKE 'Synthetic Album %' ORDER BY folded LIMIT 16""", (account,)).fetchall()
        for index, (album, _, _) in enumerate(albums):
            cover = "for-you-" + album
            db.execute("""DELETE FROM track_starts WHERE server=? AND track IN
                          (SELECT id FROM items WHERE server=? AND kind='track' AND parent=?)""",
                       (account, account, album))
            db.execute("""UPDATE items SET cover=?, created=datetime('now','-2 days'),played=NULL,plays=0
                          WHERE server=? AND kind='album' AND id=?""", (cover, account, album))
            key = hashlib.sha256(b"thumbnail-v1" + account.encode() + (192).to_bytes(4, "big") + cover.encode()).hexdigest()
            (config / "cache/covers" / key).write_bytes(covers[index].read_bytes())
        return albums[0][1] + " · " + albums[0][2]


def exercise(w, config):
    from interactions import until
    tile = seed(w, config)
    w.click("For You", ("list item",))
    w.click("Refresh")
    w.node("Play all · On repeat")
    w.library_size_is(1744, 921)
    w.loop_mode("Track")
    w.click("Albums", ("radio button",))
    w.node(lambda label: label.startswith("Shared Voices · "), ("button",))
    w.click("Play all · On repeat")
    w.playing("Shared Voices")
    w.click("Tracks", ("radio button",))
    w.node(lambda label: label.startswith("Shared Voices · "), ("list item",))
    for mode, playing in [("Light", False), ("Dark", True)]:
        w.click("Settings", ("list item",))
        w.click("Appearance", ("page tab", "tab"))
        w.click(mode)
        w.checked(mode, True)
        w.click("For You", ("list item",))
        w.playback(playing)
        w.node("Play all · Never played")
        # A single pointer click opens a real album and preserves playback.
        prior_track = w.mpris("Metadata")["mpris:trackid"]
        w.click(tile, ("button",), fx=0.5, fy=0.4)
        w.node("Tracks · " + tile.split(" · ")[0])
        assert w.mpris("PlaybackStatus") == ("Playing" if playing else "Paused")
        assert w.mpris("Metadata")["mpris:trackid"] == prior_track
        w.click("Back")
        box = w.rect(w.node(tile, ("button",)))
        badge = (box.x + 24, box.y + box.width - 24)
        w.point(*badge)
        time.sleep(0.45)
        w.click_at(*badge)
        until(lambda: w.mpris("Metadata").get("xesam:album") == tile.split(" · ")[0],
              "Album play badge did not start its own album")
        w.node("Play all · Never played")
        w.click("Play all · On repeat")
        w.playing("Shared Voices")
        until(lambda: w.mpris("PlaybackStatus") == "Playing", "Shelf did not start playback")
        w.click("Add to queue · On repeat")
        w.click("Toggle queue")
        w.node(lambda n: n.startswith("3 tracks up next"))
        w.click("Close queue")
        w.click("Shuffle · On repeat")
        until(lambda: w.mpris("Metadata").get("xesam:title") in ("Shared Voices","Continuous Sine Part 1"),
              "Shelf shuffle escaped the displayed tracks")
        w.click("Play all · On repeat")
        w.playing("Shared Voices")
        # Tab across the shelf actions and append with Enter. Verify the exact queue size.
        w.key(15)
        w.key(15)
        w.key(28)
        w.click("Toggle queue")
        w.node(lambda n: n.startswith("3 tracks up next"))
        w.click("Close queue")
        w.click("Play all · On repeat")
        w.point(240, 55)
        w.screenshot("for-you-" + mode.lower() + "-1744x921")
        w.point(950, 720)
        w.input("wheel 18")
        time.sleep(0.5)
        w.node("Play all · New and unplayed")
        w.screenshot("for-you-" + mode.lower() + "-lower-1744x921")
        w.click("Home", ("list item",))
        print(f"PASS For You {mode.lower()} tile opens while {'playing' if playing else 'paused'}, shelf play/shuffle/queue and keyboard", flush=True)
    row_highlight(w)


def row_highlight(w):
    """Sample the blank padded part of each real row after moving the pointer away."""
    from PIL import Image
    from interactions import TRACK

    w.play_track(TRACK + "1")
    w.loop_mode("Track")
    w.click("For You", ("list item",))
    w.click(lambda label: label.startswith(TRACK + "1 ·"), ("list item",))
    w.node("Tracks · The Sine Suite")
    def row(n):
        return w.node(lambda label: label.startswith(TRACK + str(n) + " ·"), ("list item",))

    def fills():
        w.point(240, 55)
        path = w.session.profile / "row-fills.png"
        w.session.capture(path)
        with Image.open(path) as image:
            return [image.getpixel((r.x + 8, r.y + r.height // 2))[:3]
                    for r in (w.rect(row(n)) for n in (1, 2, 3))]

    def bars():
        number = w.rect(w.node("#", ("button",)))
        r = w.rect(row(1))
        path = w.session.profile / "equaliser.png"
        w.session.capture(path)
        with Image.open(path) as image:
            return image.crop((number.x + 4, r.y + 4, number.x + number.width - 4, r.y + r.height - 4)).tobytes()

    def motion(enabled):
        assert w.session.env["GSETTINGS_BACKEND"] == "keyfile"
        subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "enable-animations",
                        "true" if enabled else "false"], env=w.session.env, check=True)
        time.sleep(2.5)

    w.playback(False)
    w.point(240, 55)
    still = bars()
    assert bars() == still, "Paused equaliser moved"
    w.playback(True)
    assert any(bars() != still for _ in range(4)), "Equaliser stayed still during playback"
    try:
        motion(False)
        assert bars() == still and bars() == still, "Reduced-motion equaliser moved"
    finally:
        motion(True)
    print("PASS equaliser moves in playback and stays still when paused or under reduced motion", flush=True)
    w.click_at(*w.coordinates(row(2)))
    playing, clicked, idle = fills()
    assert clicked == idle == playing, (playing, clicked, idle)
    w.key(108)  # Down selects the third row and shows the keyboard focus ring.
    playing, idle, focused = fills()
    assert playing == idle and focused != idle, (playing, idle, focused)
    w.click_at(*w.coordinates(row(2)))
    w.session.key(0xffe3, True)
    try:
        w.click_at(*w.coordinates(row(3)))
    finally:
        w.session.key(0xffe3, False)
    w.node("2 selected")
    playing, first, second = fills()
    assert first == second and first != playing, (playing, first, second)
    w.click_at(*w.coordinates(row(1)))
    w.session.key(0xffe1, True)
    try:
        w.click_at(*w.coordinates(row(3)))
    finally:
        w.session.key(0xffe1, False)
    w.node("3 selected")
    assert len(set(fills())) == 1, "Range selection should use the same neutral background on all three rows"
    print("PASS ordinary playing-row background, plain pointer click, keyboard row, Ctrl/Shift multi-selection", flush=True)

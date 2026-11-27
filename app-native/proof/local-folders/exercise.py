#!/usr/bin/python3
"""Prove a fresh local profile in the native window on a private Mutter session."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from interactions import SERVER, Walk, until
from session import GLib, ROOT, Session


def main():
    def warn(domain, level, message):
        if not message.removeprefix("AT-SPI: ").startswith((
            "AddAccessible with unknown signature", "Unknown signature so for RemoveAccessible",
        )):
            GLib.log_default_handler(domain, level, message, None)
    GLib.log_set_handler("atspi", GLib.LogLevelFlags.LEVEL_WARNING, warn)

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("music", type=Path)
    parser.add_argument("--output", type=Path, default=Path(__file__).resolve().parent)
    parser.add_argument("--mock-portal", action="store_true", help="check directory-mode portal selection on the private bus")
    parser.add_argument("--mixed", action="store_true", help="add the loopback Navidrome fixture after mock portal selection")
    args = parser.parse_args()
    if args.mixed and not args.mock_portal:
        parser.error("--mixed requires --mock-portal")
    music = args.music.resolve()
    assert music.parent == Path("/tmp") and music.name.startswith("patina-local-")
    expected = sum(file.suffix in {".flac", ".mp3", ".opus", ".ogg"} for file in music.glob("*/*"))
    pending = music / "Watch fixture" / "watch-ready.pending"
    assert expected >= 2_000 and (args.mock_portal or pending.is_file()), (expected, pending)
    session = Session("music-folders-" + Path(os.environ["XDG_RUNTIME_DIR"]).name)
    mirror = Path(session.env["PATINA_CONFIG_DIR"]) / "library.sqlite"

    def sql(query, params=()):
        with sqlite3.connect(mirror, timeout=2) as db:
            return db.execute(query, params).fetchall()

    def load():
        return subprocess.check_output(["uptime"], text=True).strip()

    try:
        session.prepare()
        if args.mock_portal:
            chosen = music / "Album 0001"
            session.start(["/usr/bin/python3", Path(__file__).with_name("portal.py"), chosen], "portal")
            log = session.profile / "portal.log"
            until(lambda: "Ready" in log.read_text(), "FileChooser mock did not register")
        walk = Walk(session, ROOT / "target/debug/patina-player-native")
        walk.start()
        walk.node("Connect a server", ("button",))
        if args.mock_portal:
            walk.click("Play music from a folder")
            walk.node("Open library", ("button",))
            until(lambda: sql("SELECT count(*) FROM local_files") == [(20,)], "portal-selected folder did not scan")
            assert sql("SELECT path FROM local_folders") == [(os.fsencode(chosen),)]
            print(log.read_text().strip(), flush=True)
            print("The native app accepted the file URI and indexed all 20 tracks.", flush=True)
            if args.mixed:
                walk.click("Open library")
                walk.click("Settings", ("list item",))
                walk.click("Server", ("page tab", "tab"))
                walk.click("Add server")
                walk.fill("Server address", SERVER)
                walk.fill("Username", "admin")
                walk.fill("Password or API key", "patina-dev-only")
                walk.click("Allow plain HTTP", ("check box",))
                walk.click("Test connection")
                walk.node(lambda name: "extensions" in name)
                walk.click("Connect")
                until(lambda: sql("SELECT count(*) FROM servers") == [(2,)], "loopback server was not saved")
                walk.click(lambda name: name.startswith("This computer · "), ("button",))
                walk.node("This computer", ("list item",))
                walk.click("127.0.0.1:4533", ("list item",), popup_local=True)
                walk.node(lambda name: name.startswith("127.0.0.1:4533 · "), ("button",))
                walk.click(lambda name: name.startswith("127.0.0.1:4533 · "), ("button",))
                walk.click("This computer", ("list item",), popup_local=True)
                walk.node(lambda name: name.startswith("This computer · 20 tracks"), ("button",))
                print("Source switcher showed the loopback Navidrome account and This computer, and switched both ways.", flush=True)
            return
        walk.move(-320, 80)
        walk.screenshot("onboarding")
        walk.click("Play music from a folder")
        walk.node("The desktop file chooser is unavailable. Enter the folder path.")
        walk.fill("Music folder path", str(music))
        before = load()
        started = time.monotonic()
        walk.click("Add folder")
        until(lambda: sql("SELECT count(*) FROM local_folders") == [(1,)], "the folder was not added", timeout=8)
        until(lambda: sql("SELECT count(*) FROM items WHERE server='local:' AND kind='track'") == [(expected,)], "first scan did not finish", timeout=60)
        elapsed = time.monotonic() - started
        print(f"First scan, {expected} tracks: {elapsed:.3f}s | before {before} | after {load()}", flush=True)
        assert sql("SELECT source_kind FROM servers ORDER BY id") == [("local",)]
        rows = sql("""SELECT json_extract(data,'$.suffix'), count(*), count(cover)
                      FROM items WHERE server='local:' AND kind='track' GROUP BY 1 ORDER BY 1""")
        assert {row[0] for row in rows} == {"mp3", "flac", "opus", "ogg"} and all(total == art for _, total, art in rows), rows
        assert sql("SELECT count(DISTINCT embedded) FROM local_files") == [(2,)]
        print(f"Mirror formats with covers {rows}", flush=True)

        walk.click("Open library")
        walk.click(lambda name: name.startswith("Albums · "), ("list item",))
        walk.node(lambda name: name.startswith("Patina Sessions ") or "Ångström Sessions" in name)
        time.sleep(0.5)
        walk.screenshot("albums")
        walk.click("Settings", ("list item", "button"))
        walk.click("Library", ("page tab", "tab", "button"))
        walk.node(str(music))
        walk.screenshot("settings-library")
        last = sql("SELECT last_scan FROM local_folders")[0][0]
        until(lambda: int(time.time()) > last, "wall clock never advanced")
        before = load()
        started = time.monotonic()
        walk.click("Rescan")
        until(lambda: sql("SELECT last_scan FROM local_folders")[0][0] > last, "rescan did not finish", timeout=60)
        elapsed = time.monotonic() - started
        print(f"Unchanged rescan, {expected} tracks: {elapsed:.3f}s | before {before} | after {load()}", flush=True)

        # Add a supported file after setup. Both the mirror and Jump must update in this process.
        pending.rename(pending.with_suffix(".flac"))
        until(lambda: sql("SELECT count(*) FROM items WHERE server='local:' AND kind='track' AND title='Watcher Test Signal'") == [(1,)], "inotify did not add the new track")
        walk.play_track("Watcher Test Signal")
        print(f"Watcher indexed and Jump played the added track without restarting (native PID {walk.app.pid})", flush=True)
        walk.click("Home", ("list item", "button"))
        walk.click("Shuffle all")
        until(lambda: walk.mpris("Metadata").get("xesam:title") not in (None, "Watcher Test Signal"),
              "Shuffle all did not replace the one-track queue", timeout=30)
        walk.playback(True)
        until(lambda: walk.mpris("Position") > 200_000, "shuffle did not render audio")
        print("Shuffle all started playback on the private PipeWire sink", flush=True)

        walk.play_track("Signal Test Pilot")
        track_id, raw = sql("SELECT id,data FROM items WHERE server='local:' AND title='Signal Test Pilot'")[0]
        track = json.loads(raw)
        assert track["bitDepth"] == 16 and track["samplingRate"] == 48_000 and track["replayGain"]["trackGain"] == -4.0, track
        mtime, size = sql("SELECT mtime,size FROM local_files WHERE id=?", (track_id,))[0]
        key = hashlib.sha256(f"{track_id}:{mtime}:{size}".encode()).hexdigest()
        waveform = mirror.parent / f"cache/audio/waveforms/{key}.waveform"
        until(waveform.is_file, "the selected local track's waveform was not cached")
        walk.click("Open Now Playing")
        if walk.lookup("Signal acquired") is None and walk.lookup("Show lyrics"):
            walk.click("Show lyrics")
        walk.node("Signal acquired")
        walk.screenshot("local-playback")
        walk.click("Add to favourites")
        until(lambda: sql("SELECT favourite FROM patina_track_favourites WHERE track=?", (track_id,)) == [(1,)], "favourite was not saved")
        walk.click("Rate track")
        session.press("Rate 4 out of 5")
        until(lambda: sql("SELECT rating FROM local_ratings WHERE track=?", (track_id,)) == [(4,)], "rating was not saved")
        until(lambda: sql("SELECT plays FROM patina_track_plays WHERE track=?", (track_id,)) == [(1,)], "play count was not saved")
        print("Jump played the tagged FLAC directly. Sidecar lyrics, waveform, favourite, rating and play count verified.", flush=True)
        for name in ("onboarding", "albums", "settings-library", "local-playback"):
            args.output.mkdir(parents=True, exist_ok=True)
            (args.output / f"{name}.png").write_bytes((session.profile / f"{name}.png").read_bytes())
        timings = (session.profile / "native.log").read_text(errors="replace")
        for line in timings.splitlines():
            if "music folder scan finished" in line:
                print(line, flush=True)
    except Exception:
        if "walk" in locals() and walk.app and walk.app.poll() is None:
            print([(name, role) for name, role, _ in session.nodes() if name][:65], flush=True)
            walk.screenshot("failure")
        raise
    finally:
        session.close()


if __name__ == "__main__":
    main()

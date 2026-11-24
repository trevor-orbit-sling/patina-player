"""Prepare and restore the named local Navidrome tracks used by ui_now_playing.py."""
from argparse import ArgumentParser
import hashlib
import json
import os
from pathlib import Path
from shutil import copyfile, copy2
import subprocess
import time
from urllib.parse import urlencode
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[3]
BACKUP = ROOT / "target/np-fixtures"
MUSIC = Path(os.environ.get("PP_DEV_MUSIC_DIR",
    Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "patina-player-dev/music"))
SUITE = MUSIC / "real-audio/The Sine Suite"


def api(method, **params):
    salt = "patina-now-playing-proof"
    token = hashlib.md5(("patina-dev-only" + salt).encode()).hexdigest()
    query = urlencode(dict(u="admin", s=salt, t=token, v="1.16.1", c="patina-player-proof", f="json", **params))
    with urlopen(f"http://127.0.0.1:4533/rest/{method}.view?{query}", timeout=30) as response:
        data = json.load(response)["subsonic-response"]
    if data["status"] != "ok":
        raise RuntimeError(f"{method} failed")
    return data


def quick_scan():
    api("startScan", fullScan="false")
    deadline = time.monotonic() + 300
    while True:
        state = api("getScanStatus")["scanStatus"]
        if not state["scanning"]:
            if state.get("error"):
                raise RuntimeError(state["error"])
            print(f"Local Navidrome scanned {state['count']} tracks")
            return
        if time.monotonic() > deadline:
            raise TimeoutError("local Navidrome quick scan")
        time.sleep(1)


def run_ffmpeg(*args):
    subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-y", *args], check=True)


def original(index):
    return BACKUP / f"original-part{index}.flac"


def track(index):
    return SUITE / f"{index:02d} - part.flac"


def prepare():
    BACKUP.mkdir(parents=True, exist_ok=True)
    for i in range(1, 4):
        if not original(i).exists():
            copy2(track(i), original(i))
    lrc = "[offset:125]\n" + "\n".join(f"[00:{i:02}.00]Fixture lyric line {i:02}" for i in range(26))
    sweep = BACKUP / "sweep-lyrics.flac"
    run_ffmpeg("-f", "lavfi", "-i", "aevalsrc=0.18*sin(2*PI*(300*t+17*t*t))|0.18*sin(2*PI*(300*t+17*t*t)):s=48000:d=26",
               "-i", str(original(2)), "-map", "0:a", "-map_metadata", "1", "-metadata", f"LYRICS={lrc}",
               "-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24", str(sweep))
    plain = BACKUP / "plain-lyrics.flac"
    run_ffmpeg("-i", str(original(3)), "-c", "copy", "-metadata", "LYRICS=The sine travels alone.\n\nThe last note fades.", str(plain))
    copyfile(sweep, track(2))
    copyfile(plain, track(3))
    quick_scan()
    verbatim = BACKUP / "embedded-vorbis.flac"
    run_ffmpeg("-i", str(original(1)), "-c", "copy", "-metadata",
               "UNSYNCEDLYRICS=Read from the original FLAC tag.", str(verbatim))
    print(f"Cold-seek PCM reference {sweep}")


def add_unindexed_lyrics():
    # Call just before reading lyrics in the paused app so Navidrome has not indexed it.
    copyfile(BACKUP / "embedded-vorbis.flac", track(1))


def restore_first():
    copyfile(original(1), track(1))


def restore():
    for i in range(1, 4):
        copyfile(original(i), track(i))
        assert hashlib.sha256(original(i).read_bytes()).digest() == hashlib.sha256(track(i).read_bytes()).digest()
    quick_scan()
    for i in range(1, 4):
        stat = original(i).stat()
        os.utime(track(i), ns=(stat.st_atime_ns, stat.st_mtime_ns))
    print("Original FLACs restored and byte-verified")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("prepare", "restore"))
    {"prepare": prepare, "restore": restore}[parser.parse_args().action]()

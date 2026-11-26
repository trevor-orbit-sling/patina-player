#!/usr/bin/env python3
"""Generate local real-audio examples and a tagged 100,000-file MP3 library."""
from __future__ import annotations

import os
import shutil
import subprocess
from pathlib import Path

ROOT = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "patina-player-dev"
MUSIC = ROOT / "music"
SYNTHETIC = MUSIC / "synthetic"
REAL = MUSIC / "real-audio"


def run(*args: str) -> None:
    subprocess.run(args, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def write_real_audio() -> None:
    gapless = REAL / "The Sine Suite"
    other = REAL / "Tagged Examples"
    gapless.mkdir(parents=True, exist_ok=True)
    other.mkdir(parents=True, exist_ok=True)
    continuous = ROOT / "sine-suite.wav"
    run("ffmpeg", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100:duration=18", "-c:a", "pcm_s16le", str(continuous))
    for index, start in enumerate((0, 6, 12), 1):
        run("ffmpeg", "-y", "-ss", str(start), "-i", str(continuous), "-t", "6", "-c:a", "flac",
            "-metadata", "title=Continuous Sine Part " + str(index), "-metadata", "artist=Patina Test Ensemble",
            "-metadata", "album=The Sine Suite", "-metadata", "album_artist=Patina Test Ensemble",
            "-metadata", f"track={index}/3", "-metadata", "genre=Test Tone", "-metadata", "REPLAYGAIN_TRACK_GAIN=-3.20 dB",
            str(gapless / f"{index:02d} - part.flac"))
    examples = [
        ("01 - Café au lait.flac", "Björk Example", "Accented & CJK", "Été à 東京", "Alternative", 1, 3),
        ("02 - 東京の夜.flac", "山下 達郎", "Accented & CJK", "Été à 東京", "City Pop", 2, 3),
        ("03 - Shared Voices.flac", "Artist One;Artist Two", "Various Artists", "Shared Voices", "Jazz;Soul", 1, 240),
    ]
    for filename, artist, album_artist, album, genre, track, duration in examples:
        run("ffmpeg", "-y", "-f", "lavfi", "-i", f"sine=frequency={220 + 55 * track}:duration={duration}", "-c:a", "flac",
            "-metadata", f"title={Path(filename).stem[5:]}", "-metadata", f"artist={artist}", "-metadata", f"album_artist={album_artist}",
            "-metadata", f"album={album}", "-metadata", f"genre={genre}", "-metadata", f"track={track}/3",
            "-metadata", "REPLAYGAIN_TRACK_GAIN=-5.00 dB", str(other / filename))
    continuous.unlink(missing_ok=True)


def synchsafe(value: int) -> bytes:
    return bytes(((value >> 21) & 0x7F, (value >> 14) & 0x7F, (value >> 7) & 0x7F, value & 0x7F))


def frame(frame_id: str, value: str) -> bytes:
    payload = b"\x03" + value.encode("utf-8")
    return frame_id.encode("ascii") + len(payload).to_bytes(4, "big") + b"\x00\x00" + payload


def make_tag(artist: str, album_artist: str, album: str, track: int, total: int) -> bytes:
    values = (
        ("TIT2", f"Synthetic Track {track:02d}"), ("TPE1", artist), ("TPE2", album_artist),
        ("TALB", album), ("TCON", ("Ambient", "Rock", "Jazz", "Classical", "Electronic")[track % 5]),
        ("TRCK", f"{track}/{total}"), ("TXXX", "ReplayGain_Track_Gain\x00-4.00 dB"),
    )
    body = b"".join(frame(key, value) for key, value in values)
    return b"ID3\x04\x00\x00" + synchsafe(len(body)) + body


def make_synthetic() -> int:
    SYNTHETIC.mkdir(parents=True, exist_ok=True)
    template = ROOT / "silent-template.mp3"
    run("ffmpeg", "-y", "-f", "lavfi", "-i", "anullsrc=r=22050:cl=mono", "-t", "0.12", "-c:a", "libmp3lame", "-b:a", "16k", str(template))
    audio = template.read_bytes()
    template.unlink()
    artists = [f"Synthetic Artist {i:04d}" for i in range(2000)]
    artists[0], artists[1], artists[2] = "Björk Synthetic", "東京 Synthetic", "Zoë Synthetic"
    songs = 0
    for album_id in range(8000):
        artist_id = album_id % len(artists)
        artist = artists[artist_id]
        album = f"Synthetic Album {album_id:05d}"
        album_dir = SYNTHETIC / f"artist-{artist_id:04d}" / f"album-{album_id:05d}"
        album_dir.mkdir(parents=True, exist_ok=True)
        count = 13 if album_id < 4000 else 12
        for track in range(1, count + 1):
            path = album_dir / f"{track:02d} - track.mp3"
            path.write_bytes(make_tag(artist, artist, album, track, count) + audio)
            songs += 1
        if album_id and album_id % 1000 == 0:
            print(f"Generated {album_id:,}/8,000 albums ({songs:,} tracks)", flush=True)
    return songs


def main() -> None:
    ROOT.mkdir(parents=True, exist_ok=True)
    if SYNTHETIC.exists():
        shutil.rmtree(SYNTHETIC)
    write_real_audio()
    count = make_synthetic()
    print(f"Generated {count:,} synthetic MP3 tracks plus 6 real-audio FLAC examples under {MUSIC}")


if __name__ == "__main__":
    main()

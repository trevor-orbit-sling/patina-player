#!/usr/bin/env python3
"""Generate a fresh, synthetic local library (FFmpeg and mutagen required).

Run with uv run --no-project --with mutagen generate.py /tmp/patina-local-XXXXXX 10000
The destination must be a newly created, empty temporary directory.
"""

import argparse
import base64
from pathlib import Path
from tempfile import TemporaryDirectory
import subprocess

import mutagen
from mutagen.flac import Picture
from mutagen.id3 import APIC, TIT2, TPE1, TPE2, TALB, TDRC, TCON, TPOS, TRCK, TXXX, USLT


def encode(*args):
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-threads", "1", *args], check=True)


def make_album_art(path, index, size):
    colours = ["0x264653", "0xb44f39", "0x365373", "0x6c5783", "0x655c32", "0x31776e"]
    encode("-f", "lavfi", "-i", f"color={colours[index % len(colours)]}:s={size}x{size}",
           "-vf", f"drawbox=x={size // 6}:y={size // 6}:w={size * 2 // 3}:h={size // 2}:color=white@0.42:t={max(2, size // 28)},"
           f"drawbox=x={size // 2}:y={size // 2}:w={size // 3}:h={size // 3}:color=white@0.62:t={max(2, size // 24)}",
           "-frames:v", "1", "-c:v", "mjpeg", "-threads", "1", str(path))


def tag(path, album, artist, title, position, picture, embedded_lyrics):
    song = mutagen.File(path)
    data = {
        "title": title, "artist": artist, "albumartist": artist, "date": "2024",
        "genre": "Ambient", "tracknumber": str(position), "discnumber": "1",
        "replaygain_track_gain": "-4.0 dB", "replaygain_track_peak": "0.62",
        "replaygain_album_gain": "-3.0 dB", "replaygain_album_peak": "0.71",
        "musicbrainz_albumid": "05277dac-9ce8-4b07-bc6f-574cc4ccd33a",
    }
    if album:
        data["album"] = album
    lyrics = "[00:00.20]Embedded pilot signal\n[00:03.20]Second embedded cue"
    if path.suffix == ".mp3":
        if song.tags is None:
            song.add_tags()
        classes = {
            "title": TIT2, "artist": TPE1, "albumartist": TPE2, "album": TALB,
            "date": TDRC, "genre": TCON, "tracknumber": TRCK, "discnumber": TPOS,
        }
        for name, value in data.items():
            frame = classes.get(name)
            song.tags.add(frame(encoding=3, text=[value]) if frame else TXXX(encoding=3, desc=name.upper(), text=[value]))
        if picture:
            song.tags.add(APIC(encoding=3, mime="image/jpeg", type=3, data=picture))
        if embedded_lyrics:
            song.tags.add(USLT(encoding=3, lang="eng", text=lyrics))
    else:
        for name, value in data.items():
            song[name] = [value]
        if embedded_lyrics:
            song["LYRICS"] = [lyrics]
        if picture:
            art = Picture()
            art.type, art.mime, art.data = 3, "image/jpeg", picture
            if path.suffix == ".flac":
                song.add_picture(art)
            else:
                song["metadata_block_picture"] = [base64.b64encode(art.write()).decode()]
    song.save()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("count", nargs="?", type=int, default=10_000)
    args = parser.parse_args()
    root = args.destination.resolve()
    if root.parent != Path("/tmp") or not root.name.startswith("patina-local-") or any(root.iterdir()):
        parser.error("destination must be an empty /tmp/patina-local-* directory")
    with TemporaryDirectory(prefix="templates-", dir=root) as temp:
        assets = Path(temp)
        codecs = [("flac", "flac"), ("mp3", "libmp3lame"), ("opus", "libopus"), ("ogg", "libvorbis")]
        for index, (suffix, codec) in enumerate(codecs):
            encode("-f", "lavfi", "-i", f"sine=f={330 + index * 55}:r=48000:d=8",
                   "-c:a", codec, "-map_metadata", "-1", "-fflags", "+bitexact", str(assets / f"tone.{suffix}"))
        templates = {suffix: (assets / f"tone.{suffix}").read_bytes() for suffix, _ in codecs}
        art = []
        for index in range(6):
            image = assets / f"cover-{index}.jpg"
            make_album_art(image, index, 144)
            art.append(image.read_bytes())
        for index in range(args.count):
            group, offset = divmod(index, 20)
            folder = root / f"Album {group + 1:04d}"
            if offset == 0:
                folder.mkdir()
                if group % 2:
                    (folder / "folder.jpg").write_bytes(art[group % len(art)])
            suffix = codecs[index % len(codecs)][0]
            track = folder / f"{offset + 1:02d}.{suffix}"
            track.write_bytes(templates[suffix])
            album = f"Patina Sessions {group + 1:04d}"
            title = f"Signal {index + 1:05d}"
            artist = f"Waveform Ensemble {group % 12 + 1}"
            if index == 0:
                title, album, artist = "Signal Test Pilot", "Ångström Sessions", "臺灣 Synth Ensemble"
            if index == 1:
                title, album, artist = "Moonlight Relay", "Ångström Sessions", "臺灣 Synth Ensemble"
            if index == 2:
                title, album = "無名曲", None
            if index == 3:
                title = "A very long track title with spaces and punctuation " * 12
            tag(track, album, artist, title, offset + 1, art[group % len(art)] if group % 2 == 0 else None, index in (1, 4))
            if index in (0, 20, 22):
                track.with_suffix(".lrc").write_text("[00:00.20]Signal acquired\n[00:03.20]Follow the tone\n")
        watched = root / "Watch fixture"
        watched.mkdir()
        track = watched / "watch-ready.pending"
        track.write_bytes(templates["flac"])
        tag(track.rename(track.with_suffix(".flac")), "Watched Folder", "Waveform Ensemble", "Watcher Test Signal", 1, art[2], False)
        track.with_suffix(".flac").rename(track)
    print(f"Generated {args.count:,} tagged tracks and a pending watcher fixture in {root}")


if __name__ == "__main__":
    main()

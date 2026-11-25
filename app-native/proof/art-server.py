#!/usr/bin/python3
"""Serve tagged tones with original test covers from the dev container's exact Navidrome version."""

import os
from pathlib import Path
import subprocess as sp
import sys
from PIL import Image, ImageDraw, ImageFont


root = Path(__file__).resolve().parents[2]
base = root / "target/native-proof/art-fixture"
music = base / "music"
music.mkdir(parents=True, exist_ok=True)
data = base / "data"
data.mkdir(exist_ok=True)
# Extract the binary and its sole Alpine runtime into scratch storage in this checkout.
if sys.argv[1:] == ["--prepare"]:
    for path, name in [
        ("/app/navidrome", "navidrome"),
        ("/lib/ld-musl-x86_64.so.1", "musl"),
    ]:
        if not (base / name).exists():
            sp.run(
                ["podman", "cp", "patina-player-navidrome:" + path, str(base / name)],
                check=True,
            )
    sys.exit(0)
assert os.environ.get("PP_HEADLESS") == "1"
assert (base / "navidrome").is_file() and (base / "musl").is_file(), (
    "Run art-server.py --prepare first"
)
libc = base / "libc.musl-x86_64.so.1"
if not libc.exists():
    libc.symlink_to("musl")
if sp.check_output(
    ["patchelf", "--print-interpreter", base / "navidrome"], text=True
).strip() != str(base / "musl"):
    sp.run(
        [
            "patchelf",
            "--set-interpreter",
            str(base / "musl"),
            "--set-rpath",
            "$ORIGIN",
            base / "navidrome",
        ],
        check=True,
    )
font = ImageFont.truetype("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf", 28)
albums = [
    ("Night Lines", "Glass Choir", "#193e56", "#90c4d7"),
    ("Ochre Studies", "Field Tapes", "#a44e24", "#f0c67f"),
    ("Low Water", "Mira Sol", "#386553", "#b4d49a"),
    ("Station Violet", "Radio Plan", "#625076", "#d0b6c2"),
    ("Quiet Geometry", "Frame Trio", "#374043", "#e1cc97"),
    ("Paper Moons", "Linen Room", "#a95762", "#efccc2"),
]
for i, (album, artist, bg, fg) in enumerate(albums):
    folder = music / album
    folder.mkdir(exist_ok=True)
    audio = folder / "01 - Study.flac"
    if audio.exists():
        continue
    im = Image.new("RGB", (420, 420), bg)
    draw = ImageDraw.Draw(im)
    for j in range(13):
        offset = j * 15
        if i % 3 == 0:
            draw.arc(
                (-160 + offset, -65 + offset, 390 + offset, 450 + offset),
                190,
                510,
                fill=fg,
                width=3,
            )
        elif i % 3 == 1:
            draw.polygon(
                [
                    (240 + offset, 42),
                    (36 + offset, 230),
                    (62 + offset, 230),
                    (246 + offset, 42),
                ],
                fill=fg,
            )
        else:
            draw.ellipse((25 + offset, 35 + offset, 315, 340), outline=fg, width=3)
    draw.rectangle((0, 332, 420, 420), fill=bg)
    draw.text((22, 351), album, font=font, fill=fg)
    art = folder / "cover.jpg"
    im.save(art)
    sp.run(
        [
            "ffmpeg",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            f"sine=frequency={220 + 24 * i}:duration=90",
            "-i",
            str(art),
            "-map",
            "0:a",
            "-map",
            "1:v",
            "-disposition:v",
            "attached_pic",
            "-c:a",
            "flac",
            "-c:v",
            "copy",
            "-metadata",
            "title=" + album + " — Study",
            "-metadata",
            "album=" + album,
            "-metadata",
            "artist=" + artist,
            str(audio),
        ],
        check=True,
    )
env = dict(
    os.environ,
    ND_MUSICFOLDER=str(music),
    ND_DATAFOLDER=str(data),
    ND_ADDRESS="127.0.0.1",
    ND_PORT="14533",
    ND_SCANSCHEDULE="",
    ND_ENABLEEXTERNALSERVICES="false",
    ND_ENABLEINSIGHTSCOLLECTOR="false",
)
os.execve(base / "navidrome", [str(base / "navidrome")], env)

"""Generate the demo cover art for the mock library. No network, no third-party art.

Each cover is one of eight flat patterns in three colours taken from the album's hue, the same
recipe as the stand-in tiles on design/master.html. The PNGs are bundled with the mock API only;
real covers come from the server.

Run:  uv run --with pillow --with numpy python app/src/lib/api/mock/covers/gen_covers.py
"""
import math
from pathlib import Path

import numpy as np
from PIL import Image

ALBUMS = {  # id: (hue, pattern), mirrors mock/data.ts
    "satchidananda": (55, "sun"), "blue": (245, "dusk"), "green": (172, "horizon"), "heaven": (2, "arc"),
    "lamp": (95, "split"), "idler": (28, "rings"), "illinois": (225, "tiles"), "mhtrtc": (195, "dusk"),
    "promises": (320, "bars"), "vespertine": (265, "sun"), "agaetis": (215, "arc"), "eden": (140, "rings"),
    "knives": (15, "bars"), "plantasia": (125, "split"), "untrue": (255, "horizon"), "mezzanine": (40, "dusk"),
    "melody": (185, "sun"), "nothing": (290, "split"), "dummy": (235, "rings"), "saw": (60, "arc"),
    "kind": (250, "bars"),
}
SIZE, SS = 256, 2


def oklch(l, c, h):
    a, b = c * math.cos(math.radians(h)), c * math.sin(math.radians(h))
    l_, m_, s_ = l + 0.3963377774 * a + 0.2158037573 * b, l - 0.1055613458 * a - 0.0638541728 * b, l - 0.0894841775 * a - 1.2914855480 * b
    l3, m3, s3 = l_ ** 3, m_ ** 3, s_ ** 3
    rgb = (4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3,
           -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3,
           -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3)
    enc = lambda v: 12.92 * v if v <= 0.0031308 else 1.055 * v ** (1 / 2.4) - 0.055
    return np.array([min(1.0, max(0.0, enc(max(0.0, v)))) for v in rgb])


def mix(a, b, t):
    t = np.clip(t, 0, 1)[..., None]
    return a * (1 - t) + b * t


def render(hue, pat):
    c1, c2, c3 = oklch(0.7, 0.13, hue), oklch(0.4, 0.11, (hue + 38) % 360), oklch(0.92, 0.06, (hue + 330) % 360)
    n = SIZE * SS
    y, x = np.mgrid[0:n, 0:n] / n
    if pat == "sun":
        img = mix(c1, c2, y)
        img[np.hypot(x - 0.5, y - 0.64) < 0.21 * 0.71] = c3
    elif pat == "bars":
        img = np.where(((x * 7) % 1 < 0.5)[..., None], c3, c1)
        img = mix(img, np.broadcast_to(c2, img.shape), (y - 0.55) / 0.45)
    elif pat == "split":
        img = np.where((x + y < 1)[..., None], c1, c2)
        img[np.hypot(x - 0.68, y - 0.34) < 0.14 * 0.71] = c3
    elif pat == "rings":
        img = np.where(((np.hypot(x - 0.3, y - 0.34) / 0.71 / 0.12) % 1 < 0.5)[..., None], c1, c2)
    elif pat == "horizon":
        img = np.where((y < 0.44)[..., None], c3, np.where((y < 0.58)[..., None], c1, c2))
    elif pat == "dusk":
        img = mix(np.broadcast_to(c1, (n, n, 3)), c3, 1 - np.hypot((x - 0.18) / 0.9, (y - 0.12) / 0.9) / 0.56)
        img = mix(img, np.broadcast_to(c2, img.shape), 1 - np.hypot((x - 0.92) / 0.9, (y - 0.92) / 0.9) / 0.62)
    elif pat == "arc":
        t = ((np.degrees(np.arctan2(x - 0.5, 1 - y)) - 200) % 360) / 360
        img = np.select([(t < 1 / 3)[..., None], (t < 2 / 3)[..., None]], [mix(c2, c1, t * 3), mix(c1, c3, t * 3 - 1)], mix(c3, c2, t * 3 - 2))
    elif pat == "tiles":
        q = (np.floor(x * 2) % 2).astype(int) + 2 * (np.floor(y * 2) % 2).astype(int)
        fx, fy = (x * 2) % 1 - 0.5, (y * 2) % 1 - 0.5
        t = (np.degrees(np.arctan2(fx, -fy)) % 360) / 360
        img = np.select([(t < 0.25)[..., None], (t < 0.5)[..., None], (t < 0.75)[..., None]], [c1, c2, c3], c2) + 0 * q[..., None]
    else:
        raise ValueError(pat)
    return Image.fromarray((np.clip(img, 0, 1) * 255).astype(np.uint8)).resize((SIZE, SIZE), Image.LANCZOS)


here = Path(__file__).parent
total = 0
for album, (hue, pat) in ALBUMS.items():
    out = here / f"{album}.png"
    render(hue, pat).quantize(96, dither=Image.Dither.NONE).save(out, optimize=True)
    total += out.stat().st_size
print(f"wrote {len(ALBUMS)} covers, {total // 1024} KB")

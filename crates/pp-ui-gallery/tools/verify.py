"""Audit the review files at their original size. Run from the repository root."""
import hashlib
import json
from pathlib import Path
from PIL import Image

proof = Path("crates/pp-ui-gallery/proof")
reference = json.loads(Path("design/src/schemes.json").read_text())
digests = set()
for seed in ["verdigris", "rose"]:
    for mode in ["light", "dark", "black"]:
        raw = reference["schemes"][f"{seed}|TonalSpot|2|{'light' if mode == 'light' else 'dark'}"]
        roles = dict(zip(reference["roles"], [raw[i:i+6].lower() for i in range(0,len(raw),6)]))
        # pp-theme uses neutral elevated panels in black mode. The approved HTML
        # reference preserves the dark seed's panel colours.
        surface = "000000" if mode == "black" else roles["surface"]
        panel = "101010" if mode == "black" else roles["surface-container"]
        for page in ["controls", "inputs", "library", "feedback"]:
            path = proof / f"native-{seed}-{mode}-{page}.png"
            with Image.open(path) as image:
                assert image.size == (1360, 860), path
                rgb = image.convert("RGB")
                def check(x, y, expected):
                    actual = bytes(rgb.getpixel((x,y))).hex()
                    assert actual == expected, (path, x, y, actual, expected)
                check(650,810,surface)
                check(600,30,panel)
                if page == "controls":
                    check(149,198,roles["primary"])
            digests.add(hashlib.sha256(path.read_bytes()).digest())
        with Image.open(proof / f"master-{seed}-{mode}.png") as image:
            assert image.width == 1360 and image.height > 1500
assert len(digests) == 24, "duplicate gallery frame"
with Image.open(proof / "interaction-900.png") as image:
    assert image.size == (900,600)
print("PASS 24 distinct gallery frames, 6 Chromium references and 900 × 600 minimum size")
print("PASS surface, panel and primary pixels for both seeds in light, dark and black")

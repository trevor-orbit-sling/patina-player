#!/usr/bin/python3
"""Prepare a changing, local-only cached audio track for the release CPU proof."""
import hashlib
import json
import sqlite3
import subprocess
from pathlib import Path

TRACK_ID = "patina-proof-noise-spectrum-90s"
CREATED = "2026-01-01T00:00:00Z"
PAGE = 64 * 1024

def seed(s):
    path = s.profile / "proof-spectrum-noise.flac"
    if not path.exists():
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                        "anoisesrc=color=pink:amplitude=0.5:sample_rate=44100:seed=19",
                        "-t", "90", "-c:a", "flac", str(path)], check=True)
    audio = path.read_bytes()
    db = sqlite3.connect(s.profile / "config/player/library.sqlite", timeout=30)
    db.row_factory = sqlite3.Row
    original = db.execute("SELECT * FROM items WHERE kind='track' AND title='Continuous Sine Part 1'").fetchone()
    assert original is not None
    fields = dict(original); fields.pop("rowid")
    raw = json.loads(fields["data"])
    raw.update(id=TRACK_ID, title="Spectrum proof noise", duration=90, size=len(audio), created=CREATED)
    fields.update(id=TRACK_ID, title="Spectrum proof noise", folded="spectrum proof noise", duration=90, data=json.dumps(raw), created=CREATED, cover="proof-sine-cover")
    columns = list(fields)
    db.execute("INSERT OR REPLACE INTO items (" + ",".join(columns) + ") VALUES (" + ",".join("?" for _ in columns) + ")", [fields[x] for x in columns])
    server = fields["server"]; db.commit(); db.close()
    # This cache key is unique to the synthetic proof track; no server data is modified.
    key = f'{server}/{TRACK_ID}:Some({len(audio)}):Some("{CREATED}"):raw'
    digest = hashlib.sha256(key.encode()).hexdigest()
    cache = s.profile / "config/player/cache/audio"; cache.mkdir(parents=True, exist_ok=True)
    for start in range(0, len(audio), PAGE):
        page = cache / f"{digest}-{start}"
        if not page.exists():
            with page.open("xb") as out:
                out.write(len(audio).to_bytes(8, "little")); out.write(b"\x01"); out.write(audio[start:start + PAGE])
    cover = s.profile / "config/player/cache/covers"; cover.mkdir(parents=True, exist_ok=True)
    art = (Path(__file__).resolve().parents[3] / "app/src/lib/api/mock/covers/vespertine.png").read_bytes()
    for size in (96, 144, 256, 1024):
        key = hashlib.sha256(b"thumbnail-v1" + server.encode() + size.to_bytes(4, "big") + b"proof-sine-cover").hexdigest()
        (cover / key).write_bytes(art)
    views = s.profile / "config/player/views.json"
    doc = json.loads(views.read_text()); doc["session.queue"] = {"ids": [TRACK_ID], "index": 0, "positionSecs": 0}
    doc.setdefault("ui", {})["spectrum"] = {"on": True}; views.write_text(json.dumps(doc))

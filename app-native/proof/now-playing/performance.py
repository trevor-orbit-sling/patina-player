#!/usr/bin/python3
"""Load-qualified CPU and PSS on a private sink and local Navidrome sine queue."""
import hashlib
import json
import os
import sqlite3
import sys
import time
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT
s = Session("now-playing-n5")

def seed():
    db = sqlite3.connect(s.profile / "config/player/library.sqlite", timeout=30)
    rows = db.execute("SELECT server,id,parent FROM items WHERE kind='track' AND title LIKE 'Continuous Sine Part %' ORDER BY title").fetchall()
    assert len(rows) == 3, rows
    server, _, album = rows[0]
    db.execute("UPDATE items SET cover=? WHERE server=? AND (id=? OR parent=?)", ("proof-sine-cover", server, album, album))
    db.commit(); db.close()
    cache = s.profile / "config/player/cache/covers"; cache.mkdir(parents=True, exist_ok=True)
    art = (ROOT / "app/src/lib/api/mock/covers/vespertine.png").read_bytes()
    for size in (96, 144, 256, 1024):
        key = hashlib.sha256(b"thumbnail-v1" + server.encode() + size.to_bytes(4, "big") + b"proof-sine-cover").hexdigest()
        (cache / key).write_bytes(art)
    path = s.profile / "config/player/views.json"
    data = json.loads(path.read_text()); data["session.queue"] = {"ids": [r[1] for r in rows], "index": 0, "positionSecs": 0}
    data.setdefault("ui", {})["spectrum"] = {"on": True}; path.write_text(json.dumps(data))

def cpu_ticks(pid):
    text = Path(f"/proc/{pid}/stat").read_text(); fields = text[text.rfind(")") + 2:].split()
    return int(fields[11]) + int(fields[12])

def pss(pid):
    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
        if line.startswith("Pss:"):
            return int(line.split()[1])
    raise RuntimeError("PSS unavailable")

def sample(pid):
    loads = [os.getloadavg()[0]]
    before = cpu_ticks(pid); start = time.monotonic(); time.sleep(6)
    loads.append(os.getloadavg()[0]); time.sleep(6)
    end = time.monotonic(); after = cpu_ticks(pid); memory = pss(pid); loads.append(os.getloadavg()[0])
    return {"loads": loads, "cpuPercentOfOneCore": (after-before) / os.sysconf("SC_CLK_TCK") / (end-start) * 100, "pssKiB": memory, "seconds": end-start}

try:
    load = os.getloadavg()[0]
    if load >= 8:
        print(f"Not sampled: initial load {load:.2f} is not below 8", flush=True)
        sys.exit(2)
    seed(); s.prepare()
    app = s.start([ROOT / "target/debug/patina-player-native"], "performance")
    s.find("Open Now Playing", timeout=30)
    log = s.profile / "performance.log"
    deadline = time.monotonic() + 60
    while "library sync complete" not in log.read_text():
        if time.monotonic() > deadline:
            raise RuntimeError("Incremental sync did not finish before sampling")
        time.sleep(0.5)
    s.press("Play"); s.find("Pause", timeout=30)
    s.press("Open Now Playing"); s.find("Turn spectrum off")
    s.press("Repeat")
    time.sleep(3)
    load = os.getloadavg()[0]
    if load >= 8:
        print(f"Not sampled: load after startup is {load:.2f}", flush=True)
        sys.exit(2)
    on = sample(app.pid)
    if any(value >= 8 for value in on["loads"]):
        print("Not recorded: load exceeded the limit during the on sample:", on["loads"], flush=True)
        sys.exit(2)
    s.press("Turn spectrum off"); s.find("Turn spectrum on")
    off = sample(app.pid)
    loads = on["loads"] + off["loads"]
    if any(value >= 8 for value in loads):
        print("Not recorded: load exceeded the limit during sampling:", loads, flush=True)
        sys.exit(2)
    result = {"spectrumOn": on, "spectrumOff": off, "note": "Private Mutter, private PipeWire sink, local Navidrome sine queue; one native process."}
    (HERE / "performance.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result), flush=True)
finally:
    s.close()

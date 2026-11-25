#!/usr/bin/python3
"""Measure an isolated release player; discard samples if machine load reaches 8."""
import hashlib
import json
import os
import sqlite3
import subprocess
import sys
import time
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT, Atspi
s = Session("now-playing-n5")
rate = os.environ.get("PP_PROOF_RATE", "60")
assert rate in ("30", "60")
binary = ROOT / "target/release/patina-player-native"

def load():
    value = os.getloadavg()[0]
    if value >= 8:
        raise RuntimeError(f"Discarded: load {value:.2f} is not below 8")
    return value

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

def ticks(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().split(") ", 1)[1].split()
    return int(fields[11]) + int(fields[12])

def pss(pid):
    return next(int(line.split()[1]) for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines() if line.startswith("Pss:"))

def seek_start():
    slider = s.find("Playback position", "slider")
    assert slider.get_component_iface().grab_focus()
    time.sleep(0.2)
    s.key(0xFF50, True); s.key(0xFF50, False)
    s.find("0:00", timeout=10)
    time.sleep(0.4)

def sample(pid):
    # The local sine tracks are six seconds long. Seek between short samples so
    # track transitions and cover loading do not contaminate the measurement.
    seek_start()
    loads = [load()]; start = time.monotonic(); before = ticks(pid)
    for _ in range(3):
        time.sleep(1); loads.append(load())
    after = ticks(pid); elapsed = time.monotonic() - start; memory = pss(pid)
    assert s.find("Continuous Sine Part 1", timeout=1), "Track changed during sample"
    return {"loads": loads, "seconds": elapsed, "cpuPercentOfOneCore": (after-before) / os.sysconf("SC_CLK_TCK") / elapsed * 100, "pssKiB": memory}

try:
    load(); seed(); s.prepare(); s.env["PATINA_NATIVE_SPECTRUM_HZ"] = rate
    s.env["PATINA_NATIVE_SPECTRUM_TRACE"] = "1"
    app = s.start([binary], "performance-release")
    s.find("Open Now Playing", timeout=45)
    log = s.profile / "performance-release.log"
    deadline = time.monotonic() + 90
    while "library sync complete" not in log.read_text():
        if time.monotonic() > deadline: raise RuntimeError("Sync did not finish")
        time.sleep(0.5)
    s.press("Play"); s.find("Pause", timeout=30)
    s.press("Open Now Playing"); s.find("Turn spectrum off")
    time.sleep(1); load()
    # Three independent samples per state, interleaved to limit drift.
    on, off = [], []
    for i in range(3):
        on.append(sample(app.pid))
        s.press("Turn spectrum off"); s.find("Turn spectrum on")
        off.append(sample(app.pid))
        if i < 2:
            s.press("Turn spectrum on"); s.find("Turn spectrum off")
    activity = [line for line in log.read_text().splitlines() if "Spectrum input sample" in line]
    assert activity, "No spectrum activity diagnostic was observed"
    result = {"rate": int(rate), "spectrumOn": on, "spectrumOff": off, "spectrumActivity": activity,
              "binarySha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "sourceCommit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
              "note": "Private Mutter and PipeWire null sink, local dev Navidrome; release binary, three 3-second samples per state, seeked before each sample."}
    (HERE / f"performance-release-{rate}.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result), flush=True)
finally:
    s.close()

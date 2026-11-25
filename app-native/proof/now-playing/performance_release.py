#!/usr/bin/python3
"""Measure an isolated release player; discard samples if machine load reaches 8."""
import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from session import Session, ROOT
from performance_fixture import seed
s = Session("now-playing-n5")
rate = os.environ.get("PP_PROOF_RATE", "60")
assert rate in ("30", "60")
binary = ROOT / "target/release/patina-player-native"
allow_provisional = os.environ.get("PP_PROVISIONAL") == "1"
observed_loads = []

def load():
    value = os.getloadavg()[0]
    observed_loads.append(value)
    if value >= 8 and not allow_provisional:
        raise RuntimeError(f"Discarded: load {value:.2f} is not below 8")
    return value

def ticks(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().split(") ", 1)[1].split()
    return int(fields[11]) + int(fields[12])

def pss(pid):
    return next(int(line.split()[1]) for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines() if line.startswith("Pss:"))

def sample(pid):
    loads = [load()]; start = time.monotonic(); before = ticks(pid)
    for _ in range(8):
        time.sleep(1); loads.append(load())
    after = ticks(pid); elapsed = time.monotonic() - start; memory = pss(pid)
    assert s.find("Spectrum proof noise", timeout=1), "Track changed during sample"
    return {"loads": loads, "seconds": elapsed, "cpuPercentOfOneCore": (after-before) / os.sysconf("SC_CLK_TCK") / elapsed * 100, "pssKiB": memory}

try:
    load(); seed(s); s.prepare(); s.env["PATINA_NATIVE_SPECTRUM_HZ"] = rate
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
    # Two independent samples per state, interleaved to limit drift.
    on, off = [], []
    for i in range(2):
        on.append(sample(app.pid))
        s.press("Turn spectrum off"); s.find("Turn spectrum on")
        off.append(sample(app.pid))
        if i < 1:
            s.press("Turn spectrum on"); s.find("Turn spectrum off")
    activity = [line for line in log.read_text().splitlines() if "Spectrum input sample" in line]
    assert activity, "No spectrum activity diagnostic was observed"
    result = {"rate": int(rate), "spectrumOn": on, "spectrumOff": off, "spectrumActivity": activity,
              "provisional": any(value >= 8 for value in observed_loads), "allObservedLoads": observed_loads,
              "binarySha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "sourceCommit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
              "note": "Private Mutter and PipeWire null sink; isolated cached 90-second generated pink noise with dev account metadata; release binary, two 8-second samples per state."}
    (HERE / f"performance-release-{rate}.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result), flush=True)
finally:
    s.close()

#!/usr/bin/python3
"""Process launch through the first femtovg AfterRendering callback; five idle process-tree PSS samples."""

import json
import os
import select
import statistics
import subprocess as sp
import time
from pathlib import Path
from session import Session, ROOT, OUT


def pss(pid):
    p = Path("/proc") / str(pid)
    children = set()
    for thread in (p / "task").iterdir():
        try:
            children.update((thread / "children").read_text().split())
        except FileNotFoundError:
            pass
    kb = int(
        next(
            l
            for l in (p / "smaps_rollup").read_text().splitlines()
            if l.startswith("Pss:")
        ).split()[1]
    )
    return kb + sum(pss(int(c)) for c in children)


s = Session(os.environ.get("PP_PROOF_PROFILE", "full-library"))
try:
    s.prepare()
    binary = ROOT / "target/release/patina-player-native"
    assert (s.profile / "config/player/library.sqlite").is_file()
    while True:
        while os.getloadavg()[0] >= 8:
            time.sleep(5)
        loads = [os.getloadavg()[0]]
        env = dict(
            s.env,
            PATINA_FRAME_PROBE="1",
            PATINA_LOG="pp_app=info,patina_player_native=info",
        )
        started = time.perf_counter()
        proc = sp.Popen([binary], env=env, stdout=sp.DEVNULL, stderr=sp.PIPE, bufsize=0)
        s.processes.append(proc)
        frame = None
        synced = False
        end = time.monotonic() + 300
        while time.monotonic() < end and (frame is None or not synced):
            loads.append(os.getloadavg()[0])
            if select.select([proc.stderr], [], [], 0.5)[0]:
                line = proc.stderr.readline()
                if b"PATINA_FIRST_FRAME" in line:
                    frame = 1000 * (time.perf_counter() - started)
                if b"library sync complete" in line:
                    synced = True
                if not line and proc.poll() is not None:
                    raise RuntimeError(proc.returncode)
        assert frame is not None and synced
        time.sleep(1)
        samples = []
        for _ in range(5):
            loads.append(os.getloadavg()[0])
            samples.append(round(pss(proc.pid) / 1024, 2))
            time.sleep(1)
        loads.append(os.getloadavg()[0])
        proc.terminate()
        proc.wait(6)
        if max(loads) < 8:
            break
    result = {
        "build": "release",
        "profile": "Home after local 100,006-track sync",
        "first_frame_ms": round(frame, 1),
        "measurement": "process launch to femtovg AfterRendering acknowledgement",
        "pss_samples_mib": samples,
        "idle_tree_pss_mib": statistics.median(samples),
        "max_one_minute_load": max(loads),
    }
    (OUT / "performance.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result), flush=True)
finally:
    s.close()

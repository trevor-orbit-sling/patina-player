"""Measure the release player in a private, synced copy of the interaction profile."""
import hashlib
import json
import os
import sqlite3
import sys
import time
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent / "now-playing"))
from performance_fixture import seed
from session import ROOT, Session


def ticks(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def backdrop(session):
    path = session.profile / "backdrop.png"
    session.capture(path)
    with Image.open(path) as image:
        assert image.size == (1744, 921), image.size
        return np.asarray(image.convert("RGB").crop((50, 55, 1000, 150))).astype(float)


def trial(s, binary, moving):
    config = s.profile / "config/player"
    seed(s)
    views = config / "views.json"
    doc = json.loads(views.read_text())
    doc["ui"].update(spectrum={"on": False}, nowPlaying={"movingBackground": moving})
    views.write_text(json.dumps(doc))
    (config / "window.json").write_text(json.dumps(dict(width=1744, height=921, maximised=True, x=None, y=None, sidebar_width=232, queue_width=320)))
    app = s.start([binary], "release-cpu")
    try:
        s.find("Open Now Playing", timeout=45)
        log = s.profile / "release-cpu.log"
        deadline = time.monotonic() + 120
        while "library sync complete" not in log.read_text():
            assert time.monotonic() < deadline, "Dev library sync did not finish"
            time.sleep(.25)
        s.press("Play")
        s.find("Pause", timeout=30)
        s.press("Open Now Playing")
        s.find("Spectrum proof noise")
        s.find("Turn spectrum on")
        time.sleep(2)
        initial = backdrop(s)
        assert initial.std() > 2, "Missing album texture"
        loads = [os.getloadavg()[0]]
        before = ticks(app.pid)
        start = time.monotonic()
        for _ in range(12):
            time.sleep(1)
            loads.append(os.getloadavg()[0])
        elapsed = time.monotonic() - start
        cpu = 100 * (ticks(app.pid) - before) / os.sysconf("SC_CLK_TCK") / elapsed
        s.find("Pause")
        delta = np.abs(initial - backdrop(s)).mean()
        assert (delta > 0.04 if moving else delta == 0), (moving, delta)
        result = dict(moving=moving, seconds=round(elapsed, 3), cpuPercentOfOneCore=round(cpu, 3),
                      oneMinuteLoad=loads, backgroundPixelMeanChange=round(float(delta), 4))
        print(json.dumps(result), flush=True)
        return result
    finally:
        app.terminate()
        app.wait(15)


def main():
    s = Session("np3-cpu")
    binary = ROOT / "target/release/patina-player-native"
    with sqlite3.connect(s.profile / "config/player/library.sqlite") as db:
        assert {row[0].rstrip("/") for row in db.execute("SELECT address FROM servers")} == {"http://127.0.0.1:4533"}
    try:
        s.prepare()
        samples = []
        high_since = None
        provisional = False
        while len(samples) < 4:
            load = os.getloadavg()[0]
            if load >= 8:
                if high_since is None:
                    high_since = time.monotonic()
                provisional = time.monotonic() - high_since >= 20 * 60
                if not provisional:
                    print(f"Waiting for one-minute load below 8 ({load:.2f})", flush=True)
                    time.sleep(15)
                    continue
            else:
                high_since = None
            r = trial(s, binary, (True, False, False, True)[len(samples)])
            if max(r["oneMinuteLoad"]) < 8 or provisional:
                samples.append(r)
        result = dict(binarySha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                      samples=samples, provisional=any(max(r["oneMinuteLoad"]) >= 8 for r in samples))
        (HERE / "cpu.json").write_text(json.dumps(result, indent=2) + "\n")
    finally:
        s.close()


if __name__ == "__main__":
    main()

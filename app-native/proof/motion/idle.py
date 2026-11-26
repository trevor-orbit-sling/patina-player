"""Compare native player CPU after the queue closes in the private headless session."""

import argparse
import hashlib
import json
import os
import sqlite3
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from interactions import SERVER, Session, Walk, onboard, prepare_queue


def ticks(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def stop(walk):
    walk.app.terminate()
    walk.app.wait(15)


def trial(walk, binary, name, attempt, seconds):
    walk.start(binary, f"idle-{name}-{attempt}")
    try:
        assert walk.mpris("PlaybackStatus") == "Paused"
        walk.click("Toggle queue")
        walk.click("Close queue")
        walk.absent("Close queue")
        walk.point(240, 80)
        time.sleep(2)
        loads = [os.getloadavg()[0]]
        start = time.monotonic()
        before = ticks(walk.app.pid)
        for _ in range(seconds):
            time.sleep(1)
            loads.append(os.getloadavg()[0])
        cpu_ticks = ticks(walk.app.pid) - before
        elapsed = time.monotonic() - start
        assert walk.mpris("PlaybackStatus") == "Paused"
        return {
            "build": name,
            "attempt": attempt,
            "seconds": round(elapsed, 3),
            "processCpuTicks": cpu_ticks,
            "cpuPercentOfOneCore": round(100 * cpu_ticks / os.sysconf("SC_CLK_TCK") / elapsed, 3),
            "oneMinuteLoad": loads,
            "accepted": max(loads) < 8,
        }
    finally:
        stop(walk)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--seconds", type=int, default=12)
    parser.add_argument("--replay", help="Reuse a private interaction proof profile")
    args = parser.parse_args()
    assert args.seconds > 0
    binary = {"before": args.before.resolve(), "after": args.after.resolve()}
    hashes = {name: digest(path) for name, path in binary.items()}
    assert hashes["before"] != hashes["after"], "Idle comparison requires two builds"
    session = Session(args.replay or "idle-motion-" + Path(os.environ["XDG_RUNTIME_DIR"]).name)
    config = session.profile / "config/player"
    if args.replay:
        with sqlite3.connect(config / "library.sqlite") as db:
            assert {row[0].rstrip("/") for row in db.execute("SELECT address FROM servers")} == {SERVER}
    try:
        session.prepare()
        walk = Walk(session, binary["before"])
        walk.start()
        if not args.replay:
            onboard(walk)
        prepare_queue(walk, config, size=(1744, 921), replay=bool(args.replay))
        stop(walk)
        samples = []
        for name in ("before", "after", "after", "before"):
            wait_started = time.monotonic()
            while True:
                while os.getloadavg()[0] >= 8:
                    assert time.monotonic() - wait_started < 600, "CPU load stayed at or above 8"
                    time.sleep(10)
                result = trial(walk, binary[name], name, len(samples), args.seconds)
                samples.append(result)
                print(json.dumps(result), flush=True)
                args.output.write_text(json.dumps({"binarySha256": hashes, "samples": samples}, indent=2) + "\n")
                if result["accepted"]:
                    break
                assert time.monotonic() - wait_started < 600, "No valid CPU sample below load 8"
    finally:
        session.close()


if __name__ == "__main__":
    main()

#!/usr/bin/python3
"""Measure the debug Albums grid on a load-qualified private 180 Hz monitor."""

import json
import os
import re
import statistics
import subprocess
import time

from interaction import Pointer, waits_until
from run import ROOT, Session, capture, go, one, window


def load():
    return os.getloadavg()[0]


def frames(lines, elapsed):
    request = re.compile(r"wl_surface#\d+\.frame\(new id wl_callback#(\d+)\)")
    done = re.compile(r"wl_callback#(\d+)\.done\((\d+)\)")
    presented = re.compile(
        r"wp_presentation_feedback#\d+\.presented\((\d+), (\d+), (\d+),"
    )
    pending, callbacks, presentations = set(), [], []
    for line in lines:
        if (m := request.search(line)) and "{mesa" not in line:
            pending.add(int(m.group(1)))
        if m := done.search(line):
            ident, stamp = map(int, m.groups())
            if ident in pending:
                pending.remove(ident)
                callbacks.append(stamp)
        if m := presented.search(line):
            hi, lo, ns = map(int, m.groups())
            presentations.append(((hi << 32) | lo) * 1_000_000_000 + ns)
    deltas = [b - a for a, b in zip(callbacks, callbacks[1:]) if b > a]
    return dict(
        frame_callbacks=len(callbacks),
        presentations=len(presentations),
        observed_callback_hz=round(len(callbacks) / elapsed, 1),
        callback_median_ms=statistics.median(deltas) if deltas else None,
        callback_p95_ms=sorted(deltas)[int(0.95 * (len(deltas) - 1))]
        if deltas
        else None,
        callbacks_within_1_5_refresh_periods=round(
            100 * sum(d <= 1000 * 1.5 / 180 for d in deltas) / len(deltas), 1
        )
        if deltas
        else None,
    )


def main():
    s = Session(os.environ.get("PP_BROWSE_PROFILE", "n5-browse"))
    dest = ROOT / "target/native-proof/n5-browse-results/fling.json"
    dest.parent.mkdir(parents=True, exist_ok=True)
    try:
        s.prepare()
        mode = subprocess.check_output(
            [
                "gdbus",
                "call",
                "--session",
                "--dest",
                "org.gnome.Mutter.DisplayConfig",
                "--object-path",
                "/org/gnome/Mutter/DisplayConfig",
                "--method",
                "org.gnome.Mutter.DisplayConfig.GetCurrentState",
            ],
            text=True,
        )
        assert "@180.000" in mode, mode
        p = window(s, 1280, 800, diagnostic=True)
        s.find("Jump")
        go(s, "Albums")
        one(
            s,
            lambda n, _: n.startswith("8,00") and n.endswith("albums"),
            "full album grid",
        )
        trace = s.profile / "browse-1280.log"
        cursor = Pointer(s, trace)
        if os.environ.get("PP_BROWSE_FLING_SMOKE") == "1":

            def tiles():
                return [
                    n
                    for n, role, _ in s.nodes()
                    if role == "button" and n.startswith("Synthetic Album")
                ]

            before = tiles()[0]
            cursor.drag((750, 590), (750, 196))
            waits_until(
                lambda: bool(tiles()) and tiles()[0] != before,
                "Album viewport did not move",
            )
            print(
                "Album grid drag scrolled to a different window and loaded new tiles",
                flush=True,
            )
            capture(s, dest.parent / "screens/albums-after-fling.png", 1280, 800)
            cursor.close()
            s.press("close")
            p.wait(15)
            return
        cursor.point(750, 440)
        cursor.close()
        attempts = []
        waiting_loads = []
        deadline = time.monotonic() + float(
            os.environ.get("PP_LOAD_WAIT_SECONDS", "240")
        )
        while time.monotonic() < deadline:
            current_load = load()
            if current_load >= 8:
                waiting_loads.append(current_load)
                print(
                    f"Waiting for load below 8. Current load {current_load:.2f}",
                    flush=True,
                )
                time.sleep(15)
                continue
            loads = [load()]
            with trace.open() as log:
                log.seek(0, 2)
                start = time.monotonic()
                next_load = start
                while time.monotonic() - start < 8:
                    # Sweep the grid repeatedly, in both directions. No scripted
                    # repaint timer: only the real viewport scroll drives frames.
                    elapsed = time.monotonic() - start
                    if elapsed > next_load - start:
                        loads.append(load())
                        next_load += 0.5
                    ticks = 1 if int(elapsed / 2) % 2 == 0 else -1
                    s.remote_call("NotifyPointerAxisDiscrete", "(ui)", (0, ticks))
                    time.sleep(0.004)
                elapsed = time.monotonic() - start
                lines = log.readlines()
            time.sleep(0.5)
            loads.append(load())
            pss = None
            with open(f"/proc/{p.pid}/smaps_rollup") as mappings:
                for line in mappings:
                    if line.startswith("Pss:"):
                        pss = round(int(line.split()[1]) / 1024, 1)
            attempts.append(max(loads))
            if max(loads) < 8:
                result = dict(
                    status="qualified",
                    mode_hz=180,
                    load_max=max(loads),
                    seconds=round(elapsed, 2),
                    pss_mib_after_scroll=pss,
                    **frames(lines, elapsed),
                )
                dest.write_text(json.dumps(result, indent=2) + "\n")
                print(result, flush=True)
                return
        result = dict(
            status="load limit never held",
            mode_hz=180,
            threshold=8,
            invalid_attempt_max_loads=attempts,
            minimum_wait_load=min(waiting_loads, default=None),
        )
        dest.write_text(json.dumps(result, indent=2) + "\n")
        print(result, flush=True)
    finally:
        s.close()


if __name__ == "__main__":
    main()

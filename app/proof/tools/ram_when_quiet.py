#!/usr/bin/env python3
"""Start a proof only after one-minute load remains below 8 for 30 seconds."""
import os, sys, time
if len(sys.argv) < 2:
    raise SystemExit('usage: ram_when_quiet.py command [args...]')
quiet_since = None
while True:
    load = os.getloadavg()[0]
    now = time.monotonic()
    if load < 8:
        if quiet_since is None:
            quiet_since = now
        if now - quiet_since >= 30:
            print(f'Proof starting with one-minute load {load:.2f}', flush=True)
            os.execvp(sys.argv[1], sys.argv[1:])
    else:
        quiet_since = None
    print(f'Waiting for sustained load below 8; current load {load:.2f}', flush=True)
    time.sleep(10)

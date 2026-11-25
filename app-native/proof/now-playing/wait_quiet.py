#!/usr/bin/python3
"""Wait for a quiet machine, then run the bounded isolated release samples."""
import json
import os
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
deadline = time.monotonic() + float(os.environ.get("PP_WAIT_SECONDS", "1200"))

def measure(rate):
    while True:
        provisional = time.monotonic() >= deadline
        if not provisional:
            if os.getloadavg()[0] >= 7.2:
                time.sleep(min(15, max(0, deadline - time.monotonic())))
                continue
            time.sleep(min(5, max(0, deadline - time.monotonic())))
            provisional = time.monotonic() >= deadline
            if not provisional and os.getloadavg()[0] >= 7.2:
                continue
        env = dict(os.environ, PP_PROOF_RATE=str(rate), PP_PROVISIONAL="1" if provisional else "0")
        print(f"Starting {rate} Hz proof at load {os.getloadavg()[0]:.2f}; provisional={provisional}", flush=True)
        result = subprocess.run([str(ROOT / "app/proof/tools/headless.sh"), "/usr/bin/python3", str(HERE / "performance_release.py")], cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        (HERE / f"performance-release-{rate}.log").write_text(result.stdout)
        if result.returncode == 0:
            return json.loads((HERE / f"performance-release-{rate}.json").read_text())
        if not provisional and "Discarded: load" in result.stdout:
            print("Load exceeded the gate; discarded sample and waiting to retry", flush=True)
            time.sleep(min(15, max(0, deadline - time.monotonic())))
            continue
        print(result.stdout[-5000:], flush=True)
        raise RuntimeError(f"{rate} Hz proof failed; see its log")

try:
    result = measure(60)
    on = sum(x["cpuPercentOfOneCore"] for x in result["spectrumOn"]) / len(result["spectrumOn"])
    off = sum(x["cpuPercentOfOneCore"] for x in result["spectrumOff"]) / len(result["spectrumOff"])
    print(f"60 Hz release proof complete; on {on:.2f}%, off {off:.2f}%, difference {on-off:.2f}% of one core; provisional={result['provisional']}", flush=True)
    if on - off > 5:
        result30 = measure(30)
        on30 = sum(x["cpuPercentOfOneCore"] for x in result30["spectrumOn"]) / len(result30["spectrumOn"])
        off30 = sum(x["cpuPercentOfOneCore"] for x in result30["spectrumOff"]) / len(result30["spectrumOff"])
        print(f"30 Hz release proof complete; on {on30:.2f}%, off {off30:.2f}%, difference {on30-off30:.2f}% of one core; provisional={result30['provisional']}", flush=True)
except Exception as error:
    print(str(error), file=sys.stderr, flush=True)
    sys.exit(1)

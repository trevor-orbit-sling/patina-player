#!/usr/bin/env python3
"""Summarise Rust-only sample files, excluding all samples with load >= 8."""
import csv, statistics, sys
from collections import defaultdict
from pathlib import Path

print('| Run | Phase | Valid / total | PSS median / range MiB | Rust live median MiB | Threads | Load range |')
print('|---|---|---:|---:|---:|---:|---:|')
for name in sys.argv[1:]:
    path = Path(name)
    phases = defaultdict(list)
    with path.open(newline='') as f:
        for row in csv.DictReader(f): phases[row['phase']].append(row)
    for phase, rows in phases.items():
        valid = [r for r in rows if float(r['load_1m']) < 8]
        if not valid:
            print(f'| {path.parent.name} | {phase} | 0 / {len(rows)} | — | — | — | — |')
            continue
        pss = [int(r['pss_kib'])/1024 for r in valid]
        alloc = [int(r['rust_live_bytes'])/(1024*1024) for r in valid]
        threads = [int(r['threads']) for r in valid]
        loads = [float(r['load_1m']) for r in valid]
        print(f'| {path.parent.name} | {phase} | {len(valid)} / {len(rows)} | {statistics.median(pss):.2f} / {min(pss):.2f}–{max(pss):.2f} | {statistics.median(alloc):.2f} | {min(threads)}–{max(threads)} | {min(loads):.2f}–{max(loads):.2f} |')

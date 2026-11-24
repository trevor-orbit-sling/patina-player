#!/usr/bin/env python3
"""Summarise a ram_audit.py CSV; PSS values are summed per sample in MiB."""
import csv, statistics, sys
from collections import defaultdict
from pathlib import Path

for name in sys.argv[1:]:
    path = Path(name)
    groups = defaultdict(lambda: defaultdict(int))
    processes = defaultdict(set)
    with path.open(newline='') as f:
        for row in csv.DictReader(f):
            key = row['phase']; elapsed = float(row['elapsed_s'])
            groups[key][elapsed] += int(row['pss_kib'])
            processes[key].add(row['process'])
    print(f'\n{path}\nphase | samples | first MiB | median MiB | last MiB | peak MiB | processes')
    for phase, samples in groups.items():
        values = [samples[t]/1024 for t in sorted(samples)]
        print(f'{phase} | {len(values)} | {values[0]:.1f} | {statistics.median(values):.1f} | {values[-1]:.1f} | {max(values):.1f} | {", ".join(sorted(processes[phase]))}')

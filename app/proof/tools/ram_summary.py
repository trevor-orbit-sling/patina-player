#!/usr/bin/env python3
"""Summarise a ram_audit.py CSV; PSS values are summed per sample in MiB."""
import csv, statistics, sys
from collections import defaultdict
from pathlib import Path

for name in sys.argv[1:]:
    path = Path(name)
    groups = defaultdict(lambda: defaultdict(int))
    processes = defaultdict(set)
    per_process = defaultdict(lambda: defaultdict(lambda: defaultdict(int)))
    rejected = defaultdict(set)
    loads = defaultdict(list)
    with path.open(newline='') as f:
        for row in csv.DictReader(f):
            key = row['phase']; elapsed = float(row['elapsed_s'])
            if not row.get('load_1m') or float(row['load_1m']) >= 8:
                rejected[key].add(elapsed)
                continue
            loads[key].append(float(row['load_1m']))
            groups[key][elapsed] += int(row['pss_kib'])
            processes[key].add(row['process'])
            per_process[key][row['process']][elapsed] += int(row['pss_kib'])
    print(f'\n{path}\nExcluded samples without recorded load below 8: {sum(map(len, rejected.values()))}')
    print(f'phase | samples | first MiB | median MiB | last MiB | peak MiB | load range | processes')
    for phase, samples in groups.items():
        values = [samples[t]/1024 for t in sorted(samples)]
        suffix = f' (INVALID: {len(rejected[phase])} high-load samples omitted)' if rejected[phase] else ''
        print(f'{phase}{suffix} | {len(values)} | {values[0]:.1f} | {statistics.median(values):.1f} | {values[-1]:.1f} | {max(values):.1f} | {min(loads[phase]):.2f}–{max(loads[phase]):.2f} | {", ".join(sorted(processes[phase]))}')
        for process, samples_by_time in sorted(per_process[phase].items()):
            p = [samples_by_time[t]/1024 for t in sorted(samples_by_time)]
            print(f'  {process} | {len(p)} | {p[0]:.1f} | {statistics.median(p):.1f} | {p[-1]:.1f} | {max(p):.1f}')

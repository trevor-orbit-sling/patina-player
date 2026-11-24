#!/usr/bin/env python3
"""Run a controlled UI bake-off against a process that implements PROTOCOL.md."""
import argparse
import csv
import json
import os
import socket
import subprocess
import sys
import time
from pathlib import Path


def load():
    return float(Path('/proc/loadavg').read_text().split()[0])


def processes(root):
    found = []
    for entry in Path('/proc').iterdir():
        if not entry.name.isdigit():
            continue
        try:
            stat = (entry / 'stat').read_text().rsplit(')', 1)[1].split()
            pid, ppid = int(entry.name), int(stat[1])
            if pid == root or ppid == root or ppid in {p[0] for p in found}:
                roll = (entry / 'smaps_rollup').read_text()
                pss = int(next(x.split()[1] for x in roll.splitlines() if x.startswith('Pss:')))
                ticks = int(stat[11]) + int(stat[12])
                found.append((pid, pss, ticks))
        except (OSError, ValueError, StopIteration):
            pass
    return found


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--name', required=True)
    ap.add_argument('--out', type=Path, default=Path('bench-results'))
    ap.add_argument('--sample-seconds', type=float, default=1)
    ap.add_argument('--load-wait-seconds', type=float, default=90,
                    help='wait this long for 1-minute system load to fall below 8 before launch')
    ap.add_argument('command', nargs=argparse.REMAINDER)
    args = ap.parse_args()
    if args.command and args.command[0] == '--':
        args.command = args.command[1:]
    if not args.command:
        ap.error('provide an application launch command after --')
    args.out.mkdir(parents=True, exist_ok=True)
    preflight_start = load()
    wait_started = time.monotonic()
    while load() >= 8 and time.monotonic() - wait_started < args.load_wait_seconds:
        time.sleep(3)
    preflight_end = load()
    preflight_waited = time.monotonic() - wait_started
    sock_path = Path(os.environ.get('PP_BENCH_SOCKET', f'/tmp/pp-bench-{os.getpid()}.sock'))
    metrics_path = args.out / f'{args.name}-metrics.json'
    sock_path.unlink(missing_ok=True)
    server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    server.bind(str(sock_path)); server.listen(1); server.settimeout(0.2)
    env = dict(os.environ, PP_BENCH_SOCKET=str(sock_path), PP_BENCH_METRICS_PATH=str(metrics_path))
    started = time.monotonic()
    child = subprocess.Popen(args.command, env=env, start_new_session=True)
    conn = None
    deadline = started + 45
    while time.monotonic() < deadline and child.poll() is None and conn is None:
        try:
            conn, _ = server.accept()
        except socket.timeout:
            pass
    samples = []
    events = []
    if conn is None:
        child.terminate(); raise SystemExit('app did not connect to PP_BENCH_SOCKET within 45 s')
    stream = conn.makefile('rwb', buffering=0)

    def command(name, **kw):
        msg = json.dumps({'command': name, **kw}).encode() + b'\n'
        stream.write(msg)
        reply = json.loads(stream.readline())
        if not reply.get('ok'):
            raise RuntimeError(f'{name} failed: {reply}')
        events.append((name, time.monotonic() - started, load()))

    def measure(label, seconds):
        until = time.monotonic() + seconds
        previous = None
        hz = os.sysconf('SC_CLK_TCK')
        while time.monotonic() < until and child.poll() is None:
            now = time.monotonic()
            ps = processes(child.pid)
            ticks = sum(x[2] for x in ps)
            cpu = 0.0 if previous is None else max(0, ticks - previous[1]) / hz / (now - previous[0]) * 100
            samples.append({'scenario': label, 't_seconds': time.monotonic() - started,
                            'load': load(), 'pss_mib': sum(x[1] for x in ps) / 1024,
                            'cpu_percent': round(cpu, 2), 'cpu_ticks': ticks,
                            'processes': ';'.join(str(x[0]) for x in ps)})
            previous = (now, ticks)
            time.sleep(args.sample_seconds)

    try:
        command('ping')
        # Startup is process creation to the app's first presented-state acknowledgement.
        command('open-albums')
        startup = events[-1][1]
        startup_load = events[-1][2]
        measure('idle-albums', 15)
        command('fling', duration_ms=10000); measure('fling', 10)
        command('open-now-playing'); measure('now-playing-spectrum', 120)
        command('close-now-playing')
        for _ in range(50):
            command('open-jump'); command('close-jump')
            command('open-now-playing'); command('close-now-playing')
        measure('post-cycles', 10)
        command('quit')
    finally:
        try: child.wait(timeout=10)
        except subprocess.TimeoutExpired: child.terminate(); child.wait(timeout=5)
        conn.close(); server.close(); sock_path.unlink(missing_ok=True)
    csv_path = args.out / f'{args.name}.csv'
    with csv_path.open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=samples[0].keys()); writer.writeheader(); writer.writerows(samples)
    metrics = {}
    for label in sorted({s['scenario'] for s in samples}):
        rows = [s for s in samples if s['scenario'] == label]
        vals = [s['pss_mib'] for s in rows]
        cpus = [s['cpu_percent'] for s in rows]
        metrics[label] = {'peak_pss_mib': round(max(vals), 1),
                          'stable_pss_mib': round(sorted(vals[-5:])[len(vals[-5:]) // 2], 1),
                          'mean_cpu_percent': round(sum(cpus) / len(cpus), 2),
                          'peak_cpu_percent': round(max(cpus), 2),
                          'load_max': round(max(s['load'] for s in rows), 2)}
    try:
        toolkit_metrics = json.loads(metrics_path.read_text())
    except (OSError, json.JSONDecodeError):
        toolkit_metrics = None
    aggregate_load_max = max([s['load'] for s in samples] + [e[2] for e in events])
    summary = {'name': args.name, 'window_size_requested': os.environ.get('PP_BENCH_WINDOW_SIZE', 'toolkit default'),
               'headless_mode_requested': os.environ.get('PP_HEADLESS_SIZE', '1920x1200'),
               'load_preflight': {'start': round(preflight_start, 2), 'end': round(preflight_end, 2),
                                  'waited_seconds': round(preflight_waited, 1)},
               'first_frame_seconds': round(startup, 3), 'first_frame_load': startup_load, 'scenarios': metrics,
               'toolkit_metrics': toolkit_metrics,
               'load_max': round(aggregate_load_max, 2), 'eligible_load_lt_8': aggregate_load_max < 8,
               'samples': len(samples), 'csv': str(csv_path)}
    (args.out / f'{args.name}.json').write_text(json.dumps(summary, indent=2) + '\n')
    (args.out / f'{args.name}.md').write_text('# Benchmark summary\n\n```json\n' + json.dumps(summary, indent=2) + '\n```\n')
    print(json.dumps(summary, indent=2))


if __name__ == '__main__':
    main()

#!/usr/bin/python3
"""Compare frame intervals on the 100k dev mirror, with and without artwork tint."""
import hashlib
import json
import os
import sqlite3
import statistics
import sys
import time
from pathlib import Path
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from session import Session, ROOT, OUT

s = Session('tint-performance')
profile = s.profile / 'config/player'
cache = profile / 'cache/covers'
cache.mkdir(parents=True, exist_ok=True)
art = ROOT / 'app/src/lib/api/mock/covers/vespertine.png'
fixtures = {}
for edge in (160, 192, 224, 256):
    path = s.profile / f'fling-cover-{edge}.png'
    if not path.exists():
        with Image.open(art) as source:
            source.thumbnail((edge, edge), Image.Resampling.LANCZOS)
            source.save(path)
    fixtures[edge] = path
with sqlite3.connect(profile / 'library.sqlite') as db:
    account, address = db.execute('SELECT id,address FROM servers').fetchone()
    assert address.rstrip('/') == 'http://127.0.0.1:4533'
    albums = db.execute("SELECT id FROM items WHERE kind='album' AND server=?", (account,)).fetchall()
    assert len(albums) >= 8000
    db.execute("UPDATE items SET cover='tint-performance-' || id WHERE server=? AND kind='album'", (account,))
    for (album,) in albums:
        cover = 'tint-performance-' + album
        for size in (160, 192, 224, 256):
            key = hashlib.sha256(b'thumbnail-v1' + account.encode() + size.to_bytes(4, 'big') + cover.encode()).hexdigest()
            path = cache / key
            if not path.exists():
                os.link(fixtures[size], path)
    db.commit()

if os.environ.get("PP_FLING_SEED_ONLY"):
    print(f"Prepared {len(albums)} private cached cover fixtures", flush=True)
    sys.exit(0)

try:
    s.prepare()
    s.env.pop('PATINA_FRAME_PROBE', None)
    s.env['PATINA_FRAME_TRACE'] = '1'
    results = {}
    for name, enabled in [('off', False), ('on', True)]:
        theme = profile / 'theme.json'
        existing = json.loads(theme.read_text()) if theme.exists() else {}
        existing.update(tintArtwork=enabled, tintStrength=100, tintEverywhere=True, nowPlaying='disabled', mode='dark')
        theme.write_text(json.dumps(existing))
        p = s.start([ROOT / 'target/release/patina-player-native'], 'fling-' + name)
        s.find('Jump', timeout=60)
        log = s.profile / ('fling-' + name + '.log')
        deadline = time.monotonic() + 120
        while time.monotonic() < deadline and 'library sync complete' not in log.read_text():
            time.sleep(.25)
        assert 'library sync complete' in log.read_text(), 'development library did not settle'
        deadline = time.monotonic() + 45
        node = None
        while time.monotonic() < deadline and node is None:
            node = next((node for label, role, node in s.nodes() if role == 'list item' and (label == 'Albums' or label.startswith('Albums ·'))), None)
            if node is None: time.sleep(.1)
        assert node and node.get_action_iface().do_action(0)
        deadline = time.monotonic() + 45
        titles_before = []
        while time.monotonic() < deadline and not titles_before:
            titles_before = [label for label, role, _ in s.nodes() if role == 'button' and label.startswith('Synthetic Album') and ' · ' in label]
            if not titles_before: time.sleep(.1)
        assert titles_before, 'album grid did not load'
        time.sleep(3)
        s.capture(OUT / f'tint/fling-{name}-before.png')
        time.sleep(1)
        s.remote_call('NotifyPointerMotionRelative', '(dd)', (-10000.0, -10000.0))
        s.remote_call('NotifyPointerMotionRelative', '(dd)', (700.0, 450.0))
        while os.getloadavg()[0] >= 6.0:
            print('Waiting for load below 6.0:', os.getloadavg()[0], flush=True)
            time.sleep(5)
        before = log.stat().st_size
        loads = [os.getloadavg()[0]]
        started = time.monotonic()
        for i in range(12):
            # A fast drag followed by release exercises Flickable's kinetic scroll.
            s.remote_call('NotifyPointerMotionRelative', '(dd)', (-10000.0, -10000.0))
            s.remote_call('NotifyPointerMotionRelative', '(dd)', (700.0, 660.0))
            s.remote_call('NotifyPointerButton', '(ib)', (272, True))
            for _ in range(11):
                s.remote_call('NotifyPointerMotionRelative', '(dd)', (0.0, -38.0))
                time.sleep(.008)
            s.remote_call('NotifyPointerButton', '(ib)', (272, False))
            time.sleep(.3)
            loads.append(os.getloadavg()[0])
        duration = time.monotonic() - started
        loads.append(os.getloadavg()[0])
        end = log.stat().st_size
        time.sleep(1)
        titles_after = [label for label, role, _ in s.nodes() if role == 'button' and label.startswith('Synthetic Album') and ' · ' in label]
        assert titles_after and titles_after[0] != titles_before[0], (titles_before[:1], titles_after[:1])
        s.capture(OUT / f'tint/fling-{name}-after.png')
        with log.open('rb') as f:
            f.seek(before)
            sample = f.read(end - before).decode(errors='replace')
        intervals = [int(line.split()[-1]) / 1000 for line in sample.splitlines() if line.startswith('PATINA_FRAME_US ')]
        # The first callback can span the idle time before the gesture starts.
        # Keep every subsequent interval, including long stalls.
        if intervals and intervals[0] > 200:
            intervals.pop(0)
        intervals.sort()
        assert len(intervals) > 30, (name, len(intervals))
        assert max(loads) < 6.75, (name, loads)
        results[name] = dict(frames=len(intervals), p50_ms=statistics.median(intervals), p95_ms=intervals[(95 * len(intervals) + 99)//100 - 1], max_ms=max(intervals), over_25ms=sum(x > 25 for x in intervals), duration_s=round(duration, 2), max_load=max(loads))
        s.press('close')
        p.wait(15)
    result = {'build': 'release', 'library_albums': len(albums), 'description': '12 fast drags with release; per-frame AfterRendering intervals; cached fixture covers', 'runs': results}
    (OUT / 'tint/fling.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps(result), flush=True)
finally:
    s.close()

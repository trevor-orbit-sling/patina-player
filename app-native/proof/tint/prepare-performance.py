#!/usr/bin/python3
"""Populate an isolated mirror from the local development Navidrome."""
import sys, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'browse'))
from session import Session, ROOT
from run import sign_in, one

s = Session('tint-performance')
try:
    s.prepare()
    p = s.start([ROOT / 'target/debug/patina-player-native'], 'prepare')
    s.find('Patina Player', 'frame', timeout=45)
    if any(label == 'Connect a server' for label, _, _ in s.nodes()):
        sign_in(s)
    else:
        s.find('Jump', timeout=30)
    one(s, lambda n, _: n in ('Tracks · 100,006', 'Tracks · 100,007'), 'full dev sync', timeout=1200)
    print('PASS full development library synced', flush=True)
    s.press('close')
    p.wait(15)
finally:
    s.close()

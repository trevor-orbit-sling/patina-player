#!/usr/bin/env python3
"""Bound lyric contrast over any cover: bound both foreground tokens over a white image and token scrim."""
import json
from pathlib import Path

root = Path(__file__).resolve().parents[3]
data = json.loads((root / 'design/src/schemes.json').read_text())
roles = data['roles']
def rgb(value):
    return [int(value[i:i+2], 16) / 255 for i in (0, 2, 4)]
def luminance(c):
    linear = [v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4 for v in c]
    return sum(a*b for a,b in zip(linear, (.2126, .7152, .0722)))
def ratio(a,b):
    x,y = sorted((luminance(a), luminance(b)))
    return (y+.05)/(x+.05)
results = []
for seed in data['seeds']:
    for mode in ('light','dark','black'):
        packed = data['schemes'][f'{seed}|TonalSpot|2|{"dark" if mode == "black" else mode}']
        token = {role: rgb(packed[i*6:i*6+6]) for i,role in enumerate(roles)}
        inks = ('surface', 'surface-container-highest') if mode == 'light' else ('on-surface', 'on-surface-variant')
        for ink in inks:
            bg = [.30 + .70 * v for v in token['scrim']]
            results.append((seed, mode, ink, ratio(token[ink], bg)))
for mode in ('light','dark','black'):
    values = [v for _,m,_,v in results if m == mode]
    print(f'{mode}: minimum {min(values):.2f}:1 across five schemes and extreme covers')
assert all(v >= 4.5 for _,_,_,v in results), [r for r in results if r[3] < 4.5]

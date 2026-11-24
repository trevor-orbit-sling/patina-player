#!/bin/bash
# usage: shot.sh name  -> saves downscaled png + ui text dump
d=/home/trevor/Development/deskfonium/research/symfonium
adb exec-out screencap -p > "$d/$1.full.png"
magick "$d/$1.full.png" -resize 40% "$d/$1.png" 2>/dev/null || convert "$d/$1.full.png" -resize 40% "$d/$1.png"
rm -f "$d/$1.full.png"
adb shell rm -f /sdcard/ui.xml; sleep 1; adb shell uiautomator dump --compressed /sdcard/ui.xml >/dev/null 2>&1
adb exec-out cat /sdcard/ui.xml > "$d/$1.xml"
python3 -I - "$d/$1.xml" <<'PY'
import sys,re,xml.etree.ElementTree as E
try: t=E.parse(sys.argv[1])
except Exception as e: print("dump fail",e); sys.exit()
for n in t.iter('node'):
    s=(n.get('text') or n.get('content-desc') or '').strip()
    if s: print(f"{s[:60]!r} {n.get('bounds')}{' [click]' if n.get('clickable')=='true' else ''}")
PY

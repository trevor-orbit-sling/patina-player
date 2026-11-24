"""Scroll timing on the 100,000-track mock, in the real release window (WebKitGTK inside Tauri).

Reuses the list spike's harness unchanged (app/src/lib/spike-list/timing.ts and the Rust command
spike_list_save): ten seconds of idle frames to learn the display's cadence, then a ten-second fling
(48 viewport heights down and back from the middle of the list, or as far as the page goes), a frame
is late when its interval is over 1.5 times the idle interval, and every visible item is checked for
loaded data on every frame. Pass is 99% of frames on time and no frame with missing data.

Run:  PP_BINARY=target/release/patina-player app/proof/tools/headless.sh uv run --with selenium --with pillow python app/proof/tools/ui_fling.py
"""
import json, shutil, sys
from pathlib import Path
from ui_common import BINARY, PROOF, Log, app, errors, give_keyboard_focus, go, js, shot

RAW = PROOF / "ui-fling"
RAW.mkdir(exist_ok=True)
log = Log("ui-fling.txt", f"Scroll timing, release build {BINARY}")

FLING = """
const done = arguments[arguments.length - 1];
window.__ppProof.fling(arguments[0] || undefined).then((r) => done({ ok: true, r }), (e) => done({ ok: false, error: String(e && e.message || e) }));
"""
PREFS = "localStorage.setItem('pp-mock-settings:ui', JSON.stringify(Object.assign(JSON.parse(localStorage.getItem('pp-mock-settings:ui') || '{}'), arguments[0]))); location.reload();"

# (name, path, saved view settings to apply first, plain scroller selector or None for the page's virtual list)
RUNS = [
    ("albums-grid", "/albums", {"browse:albums": {"view": "grid", "tile": 160}}, None),
    ("albums-grid-small-tiles", "/albums", {"browse:albums": {"view": "grid", "tile": 112}}, None),
    ("albums-list", "/albums", {"browse:albums": {"view": "list"}}, None),
    ("tracks", "/tracks", {}, None),
    ("artists-grid", "/artists", {"browse:artists": {"view": "grid"}}, None),
    ("artists-list", "/artists", {"browse:artists": {"view": "list"}}, None),
    ("album-artists-grid", "/album-artists", {"browse:album-artists": {"view": "grid"}}, None),
    ("genres-list", "/genres", {"browse:genres": {"view": "list"}}, None),
    ("genres-grid", "/genres", {"browse:genres": {"view": "grid"}}, None),
    ("playlists-list", "/playlists", {"browse:playlists": {"view": "list"}}, None),
    ("playlists-grid", "/playlists", {"browse:playlists": {"view": "grid"}}, None),
    ("album-detail", "/album?id=a40", {}, None),
    ("artist-detail", "/artist?id=ar30", {}, None),
    ("playlist-detail", "/playlist?id=p3", {}, None),
    ("home", "/", {}, ".pp-main"),
    ("settings-appearance", "/settings?section=appearance", {}, ".pp-main"),
    ("queue-500-rows", "/", {}, ".pp-queue__list"),
]
only = set(sys.argv[1:])

def run(d, size_label):
    results = []
    for name, path, prefs, selector in RUNS:
        if only and name not in only: continue
        if prefs:
            js(d, PREFS, prefs)
            import time; time.sleep(1.2)
        go(d, path, 0.9)
        if name == "queue-500-rows":
            js(d, "document.querySelector('.pp-page-head .pp-btn--primary').click()")  # Shuffle all: 500 tracks in the queue
            import time; time.sleep(0.8)
            js(d, "document.querySelector('.pp-transport .pp-play').click()")  # pause: the mock clock must not re-render mid-run
        answer = d.execute_async_script(FLING, selector)
        if not answer["ok"]:
            log.note(False, f"{size_label} {name}: {answer['error']}")
            continue
        r, s = answer["r"], answer["r"]["summary"]
        setup = r["setup"]
        sample = json.loads(Path(r["path"]).read_text())["sample"]
        target = RAW / f"{size_label}-{name}.json"
        shutil.copyfile(r["path"], target)
        ok = s["passed"] and s["onTimePercent"] >= 99
        log.note(ok, f"{size_label} {name:26s} {s['onTimePercent']:6.2f}% on time  {s['lateFrames']:2d}/{s['frames']} late  {s['rateHz']:5.2f} Hz  p50/p95/p99 {s['p50Ms']:.1f}/{s['p95Ms']:.1f}/{s['p99Ms']:.1f} ms  "
                     f"missing-data frames {sample['framesMissingVisibleData']}  travel {r['travelPx']:,} px each way  {setup['totalItems']:,} items x {setup['columns']} col, row {setup['rowHeight']} px, "
                     f"viewport {setup['viewportWidth']}x{setup['viewportHeight']}, peak mounted {sample['peakMountedItems']}, pages fetched {sample['pagesFetched']}  -> ui-fling/{target.name}")
        results.append(ok)
    return results

for size in [(1280, 800), (1920, 1160)]:
    if only and size != (1280, 800): continue
    label = f"{size[0]}x{size[1]}"
    log.section(f"Window {label}")
    with app(size=size) as d:
        focused = give_keyboard_focus(d)
        idle = None
        log.note(None, f"window focused: {focused}; document visible: {js(d, 'return !document.hidden')}; {js(d, 'return navigator.userAgent')}; devicePixelRatio {js(d, 'return devicePixelRatio')}")
        run(d, label)
        shot(d, f"fling-{label}-last.png")
        log.note(not errors(d), f"no uncaught errors during the runs: {errors(d)}")
        log.note(None, f"profile left in place: {d.profile}")
sys.exit(log.done())

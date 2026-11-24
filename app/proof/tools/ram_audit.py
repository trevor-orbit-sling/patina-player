#!/usr/bin/env python3
"""Release RAM proof. Run only via headless.sh; artifacts and profile stay in this worktree.

PP_BINARY must be an absolute release binary. Example:
PP_HEADLESS_AUDIO=1 PP_BINARY=$PWD/target/release/patina-player \
  app/proof/tools/headless.sh uv run --with selenium --with pillow python app/proof/tools/ram_audit.py before
"""
import contextlib, csv, json, os, re, sqlite3, subprocess, sys, threading, time, urllib.request
from pathlib import Path
import ui_common
from ui_common import app, go, js, wait, chord, keys, Keys, give_keyboard_focus
from selenium import webdriver
from selenium.webdriver.common.options import ArgOptions
from selenium.webdriver.common.by import By

assert os.environ.get('PP_HEADLESS') == '1'
if os.getloadavg()[0] >= 8:
    raise SystemExit(f'load {os.getloadavg()[0]:.2f} is at or above the proof limit of 8')
root = Path(__file__).resolve().parents[3]
label = sys.argv[1]
assert re.fullmatch(r'[a-z0-9-]+', label)
out = root / 'app/proof' / ('ram-' + label)
out.mkdir(parents=True, exist_ok=False)
profile = out / 'profile'
profile.mkdir(mode=0o700)
for name in ('data', 'cache', 'config', 'state', 'settings'):
    (profile / name).mkdir(mode=0o700)
os.environ.update(XDG_DATA_HOME=str(profile/'data'), XDG_CACHE_HOME=str(profile/'cache'),
                  XDG_CONFIG_HOME=str(profile/'config'), XDG_STATE_HOME=str(profile/'state'))
log = open(out/'run.log', 'w', buffering=1)
def note(s):
    print(s, flush=True); print(s, file=log, flush=True)
# A private driver port prevents another proof session from receiving our commands.
@contextlib.contextmanager
def private_launch(profile_env, size):
    port = int(os.environ.get('PP_RAM_DRIVER_PORT', '15444'))
    env = dict(profile_env)
    with open(out/'driver.log', 'w') as driver_log:
        server = subprocess.Popen(['tauri-driver', '--port', str(port), '--native-port', str(port + 1)], env=env, stdout=driver_log, stderr=subprocess.STDOUT)
        try:
            for _ in range(100):
                if server.poll() is not None: raise RuntimeError('private tauri-driver exited')
                try:
                    urllib.request.urlopen(f'http://127.0.0.1:{port}/status', timeout=.5); break
                except OSError: time.sleep(.1)
            else: raise RuntimeError('private tauri-driver did not start')
            options = ArgOptions(); options.set_capability('browserName', 'wry')
            options.set_capability('tauri:options', {'application': str(ui_common.BINARY)})
            driver = webdriver.Remote(command_executor=f'http://127.0.0.1:{port}', options=options)
            try:
                wait(driver, "return innerWidth > 0 && !!document.querySelector('.pp-transport, .pp-welcome')", 30)
                if size: ui_common.resize(driver, *size)
                yield driver
            finally:
                with contextlib.suppress(Exception): driver.quit()
        finally:
            server.terminate(); server.wait(timeout=5)
def worktree_profile_environment(path):
    path = Path(path).resolve(strict=True)
    if path != profile.resolve() or not path.is_relative_to(root) or path.stat().st_mode & 0o077:
        raise RuntimeError('RAM profile must be owner-only and inside this worktree')
    env = dict(os.environ)
    for key, name in [('XDG_DATA_HOME','data'), ('XDG_CACHE_HOME','cache'), ('XDG_CONFIG_HOME','config'), ('XDG_STATE_HOME','state'), ('PATINA_CONFIG_DIR','settings')]:
        subdir = path / name
        if subdir.is_symlink() or not subdir.is_dir():
            raise RuntimeError('invalid profile subdirectory')
        env[key] = str(subdir)
    return env
ui_common.profile_environment = worktree_profile_environment
ui_common.launch = private_launch
keylog = open(out/'keyring.log', 'w')
keyring = subprocess.Popen(['/usr/libexec/oo7-daemon', '--login'], stdin=subprocess.PIPE, stdout=keylog, stderr=subprocess.STDOUT)
keyring.stdin.write(b'proof-only-keyring\n'); keyring.stdin.close()
time.sleep(1.5)
if keyring.poll() is not None: raise RuntimeError('private keyring failed')
phase = ['startup']
stop = threading.Event()
start = time.monotonic()
def sample():
    with open(out/'pss.csv', 'w', newline='', buffering=1) as f:
        writer = csv.writer(f); writer.writerow(['elapsed_s','phase','pid','process','pss_kib','swap_pss_kib','memory_some_avg10','load_1m','threads','sqlite_fds'])
        while not stop.is_set():
            procs = {}
            for p in Path('/proc').iterdir():
                if not p.name.isdigit(): continue
                try:
                    stat = (p/'stat').read_text(); tail = stat[stat.rfind(')')+2:].split()
                    procs[int(p.name)] = (int(tail[1]), (p/'comm').read_text().strip())
                except (OSError, ValueError, IndexError): pass
            roots = []
            for pid, (_, name) in procs.items():
                try:
                    proc = Path('/proc')/str(pid)
                    if os.path.samefile(proc/'exe', ui_common.BINARY) and ('PATINA_CONFIG_DIR='+str(profile/'settings')).encode() in (proc/'environ').read_bytes().split(b'\0'): roots.append(pid)
                except OSError: pass
            selected = set(roots)
            while True:
                new = {pid for pid, (parent, _) in procs.items() if parent in selected} - selected
                if not new: break
                selected |= new
            elapsed = round(time.monotonic()-start, 2)
            load = os.getloadavg()[0]
            pressure = Path('/proc/pressure/memory').read_text().split('avg10=')[1].split()[0]
            for pid in sorted(selected):
                try:
                    lines = (Path('/proc')/str(pid)/'smaps_rollup').read_text().splitlines()
                    pss = next(int(line.split()[1]) for line in lines if line.startswith('Pss:'))
                    swapped = next(int(line.split()[1]) for line in lines if line.startswith('SwapPss:'))
                    proc = Path('/proc')/str(pid)
                    status = (proc/'status').read_text().splitlines()
                    threads = next(int(line.split()[1]) for line in status if line.startswith('Threads:'))
                    fds = 0
                    for fd in (proc/'fd').iterdir():
                        try: fds += 'library.sqlite' in os.readlink(fd)
                        except OSError: pass
                    writer.writerow([elapsed, phase[0], pid, procs[pid][1], pss, swapped, pressure, load, threads, fds])
                except (OSError, StopIteration, KeyError): pass
            stop.wait(5)
thread = threading.Thread(target=sample, daemon=True); thread.start()
def button(d, text):
    js(d, "const b=[...document.querySelectorAll('button')].find(x=>x.textContent.trim().startsWith(arguments[0])); if(!b) throw Error('Missing button '+arguments[0]); b.click()", text)
    time.sleep(.4)
def field(d, sel, value):
    el=d.find_element(By.CSS_SELECTOR, sel); el.clear(); el.send_keys(value)
def mark(name, seconds=0):
    phase[0] = name; note(f'{time.monotonic()-start:.1f}s {name}')
    time.sleep(seconds)
def webview_inventory(d, name):
    data = js(d, """const images = [...document.images].filter(e => e.complete && e.naturalWidth);
        const canvases = [...document.querySelectorAll('canvas')].map(c => ({width: c.width, height: c.height}));
        const effects = [...document.querySelectorAll('*')].flatMap(e => {
          const s = getComputedStyle(e);
          const backdrop = s.backdropFilter || s.webkitBackdropFilter || 'none';
          return s.filter !== 'none' || backdrop !== 'none' || s.willChange !== 'auto'
            ? [{tag: e.tagName, className: String(e.className).slice(0,160), filter: s.filter,
                backdrop, willChange: s.willChange}] : [];
        });
        return {images: images.length, distinctImageUrls: new Set(images.map(e => e.currentSrc)).size,
          decodedPixelBytesUpperBound: images.reduce((n,e) => n + e.naturalWidth * e.naturalHeight * 4, 0),
          canvases, effects, loadedFontFaces: [...document.fonts].filter(f => f.status === 'loaded').map(f => f.family),
          performanceMemory: performance.memory || null};""")
    with (out/'webview.jsonl').open('a') as f:
        f.write(json.dumps({'phase': name, 'load_1m': os.getloadavg()[0], **data}) + '\n')
try:
    with app(profile=profile, mock=False) as d:
        wait(d, "return location.pathname === '/welcome' && !!document.querySelector('.pp-steps')", 30)
        js(d, "sessionStorage.setItem('pp-proof','1'); location.reload()")
        wait(d, "return !!window.__ppProof && location.pathname === '/welcome'", 30)
        for _ in range(15):
            with (out/'pss.csv').open() as samples:
                if sum(1 for _ in samples) > 1: break
            time.sleep(1)
        else: raise RuntimeError('PSS sampler did not find the app process')
        button(d, 'Connect a server')
        field(d,'input[type=url]','http://127.0.0.1:4533')
        field(d,'input[autocomplete=username]','admin')
        field(d,'input[autocomplete=current-password]','patina-dev-only')
        js(d,"document.querySelector('.pp-form [role=switch]').click()")
        mark('initial_full_sync')
        button(d, 'Save and connect')
        status = wait(d, "return window.__TAURI_INTERNALS__.invoke('library_sync_status').then(s => ['complete', 'error'].includes(s.status) ? s : null)", 3600)
        if status['status'] != 'complete': raise RuntimeError('initial full sync failed: ' + repr(status))
        wait(d, "return document.querySelector('.pp-card__title')?.textContent.trim() === 'Your library is ready'", 30)
        note('Initial full sync completed')
        button(d, 'Continue'); button(d, 'Open my library')
        wait(d, "return location.pathname === '/' && !!document.querySelector('.pp-shelf')", 30)
        mark('cold_idle', 60)
        webview_inventory(d, 'cold_idle')
        mark('browse')
        for path in ('/', '/albums', '/artists', '/album-artists', '/genres', '/playlists', '/tracks', '/settings?section=appearance', '/settings?section=server'):
            go(d,path,1); note('visited '+path)
        go(d,'/albums',2)
        for i in range(101):
            js(d,"const e=document.querySelector('.pp-virtual'); if(!e) throw Error('no virtual grid'); e.scrollTop=(e.scrollHeight-e.clientHeight)*arguments[0]/100",i)
            time.sleep(.1)
        note('album grid scrolled top to bottom')
        mark('after_browse', 60)
        webview_inventory(d, 'after_browse')
        go(d,'/',1)
        devices = js(d, "return window.__TAURI_INTERNALS__.invoke('player_output_devices')")
        sink = next(device['id'] for device in devices if device['id'] and device['id'].endswith(':' + os.environ['PP_PROOF_SINK']))
        js(d, "return window.__TAURI_INTERNALS__.invoke('player_set_output_device', {deviceId: arguments[0]})", sink)
        note('selected private audio sink ' + sink)
        button(d, 'Shuffle all')
        wait(d, "return !!document.querySelector('.pp-transport__open')",30)
        js(d, "document.querySelector('.pp-transport .pp-play').click()")
        give_keyboard_focus(d)
        # Post-start instrumentation observes additions/removals during the cycles only;
        # it is not an inspector count of all live listeners or garbage-collected nodes.
        js(d, """window.__ramListenerCounts = {added: 0, removed: 0, additions: {}};
            const a = EventTarget.prototype.addEventListener, r = EventTarget.prototype.removeEventListener;
            EventTarget.prototype.addEventListener = function(...args) { window.__ramListenerCounts.added++; const k = args[0] + ' / ' + (this === window ? 'window' : this === document ? 'document' : this.constructor.name) + ' / once=' + !!(args[2] && args[2].once); window.__ramListenerCounts.additions[k] = (window.__ramListenerCounts.additions[k] || 0) + 1; return a.apply(this,args) };
            EventTarget.prototype.removeEventListener = function(...args) { window.__ramListenerCounts.removed++; return r.apply(this,args) };""")
        mark('cycles')
        for i in range(50):
            js(d,"document.querySelector('.pp-transport__open').click()")
            wait(d,"return !!document.querySelector('.pp-np [aria-label=\"Back to library\"]')",10)
            js(d,"document.querySelector('.pp-np [aria-label=\"Back to library\"]').click()")
            wait(d,"return !document.querySelector('.pp-np')",10)
            chord(d, Keys.CONTROL, "k", .1)
            wait(d,"return !!document.querySelector('dialog.pp-jump[open]')",10)
            keys(d, Keys.ESCAPE, pause=.1)
            wait(d,"return !document.querySelector('dialog.pp-jump[open]')",10)
            if i%10 == 9: note(f'{i+1} cycles listener calls: ' + repr(js(d, 'return window.__ramListenerCounts')))
        mark('after_cycles', 60)
        webview_inventory(d, 'after_cycles')
        with sqlite3.connect(f"file:{profile/'settings/library.sqlite'}?mode=ro", uri=True) as db:
            ids = [row[0] for row in db.execute("select id from items where kind='track' and title like 'Continuous Sine Part %' order by title")]
        if len(ids) != 3: raise RuntimeError(f'expected three local audio fixtures, found {len(ids)}')
        js(d, "return window.__TAURI_INTERNALS__.invoke('player_set_repeat', {repeat: 'all'})")
        js(d, "return window.__TAURI_INTERNALS__.invoke('player_play_now', {trackIds: arguments[0], startIndex: 0})", ids)
        wait(d, "return window.__TAURI_INTERNALS__.invoke('player_state').then(s => s.status === 'playing')",30)
        js(d, "window.__ppProof.prefs({spectrum: {on: true}})")
        js(d, "document.querySelector('.pp-transport__open').click()")
        wait(d, "return !!document.querySelector('.pp-np__spectrum canvas')", 15)
        wait(d, "return window.__ppProof.spectrum.open === 1 && window.__ppProof.spectrum.frames > 5", 15)
        note('Now Playing open with spectrum: ' + repr(js(d, "const c=document.querySelector('.pp-np__spectrum canvas'); return [c.width,c.height,!!c.getContext('2d')]")))
        webview_inventory(d, 'playback_start')
        mark('playback')
        end=time.monotonic()+1800
        previous = None
        previous_frames = None
        while time.monotonic()<end:
            time.sleep(min(11, max(0,end-time.monotonic())))
            state=js(d,"return window.__TAURI_INTERNALS__.invoke('player_state')")
            note('playback '+repr(state))
            if state['status'] != 'playing': raise RuntimeError('playback stopped before 30 minutes')
            spectrum = js(d, "return {open: window.__ppProof.spectrum.open, frames: window.__ppProof.spectrum.frames}")
            if spectrum['open'] != 1: raise RuntimeError('spectrum subscription stopped')
            if previous_frames is not None and spectrum['frames'] <= previous_frames:
                raise RuntimeError('spectrum frames stopped')
            previous_frames = spectrum['frames']
            if previous and state['current'] == previous['current'] and abs(state['positionSecs'] - previous['positionSecs']) < 0.05:
                raise RuntimeError('playback position did not advance')
            previous = state
        mark('after_playback', 60)
        webview_inventory(d, 'after_playback')
        js(d, "document.querySelector('.pp-np [aria-label=\"Back to library\"]').click()")
        go(d,'/settings?section=server',1); mark('resync')
        button(d,'Sync now')
        wait(d,"return !document.querySelector('.pp-sync-now.is-busy')",900)
        note('UI Sync now completed (incremental, not full)')
        mark('after_resync',60)
finally:
    stop.set(); thread.join(); keyring.terminate(); keyring.wait(timeout=10); keylog.close(); log.close()

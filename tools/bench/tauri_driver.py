"""Expose the current Tauri app through the shared bench protocol using proof WebDriver helpers."""
import json
import os
import socket
import sys
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
os.environ['PP_BINARY'] = os.environ.get('PP_BINARY', str(root / 'target/release/patina-player'))
sys.path.insert(0, str(root / 'app/proof/tools'))
from ui_common import app, js, go  # noqa: E402
import ui_common  # noqa: E402


def wait_through_route(d, script, timeout=20):
    """The first-run route replaces `/` after onboarding state loads; retry a lost JS callback."""
    from selenium.common.exceptions import WebDriverException
    end = time.monotonic() + timeout
    last_error = None
    while time.monotonic() < end:
        try:
            if d.execute_script(script):
                return
        except WebDriverException as error:
            last_error = error
        time.sleep(.1)
    try:
        print(f'initial document: url={d.current_url!r}, title={d.title!r}', flush=True)
        print(d.page_source[:3000], flush=True)
        d.save_screenshot(str(Path('/tmp') / 'pp-bench-initial.png'))
    except Exception as error:
        print(f'initial document diagnostics failed: {error}', flush=True)
    if last_error:
        raise last_error
    raise TimeoutError(script)


ui_common.wait = wait_through_route

shots = root / 'tools' / 'bench' / 'screenshots'
shots.mkdir(exist_ok=True)
toolkit_metrics = {}
size = tuple(map(int, os.environ.get('PP_BENCH_WINDOW_SIZE', '1280x800').split('x')))
with app(size=size, mock=True) as driver:
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    sock.connect(os.environ['PP_BENCH_SOCKET'])
    stream = sock.makefile('rwb', buffering=0)
    try:
        while True:
            request = json.loads(stream.readline())
            name = request['command']
            try:
                if name == 'ping':
                    pass
                elif name == 'open-albums':
                    go(driver, '/albums?mock=demo', .5)
                    driver.save_screenshot(str(shots / 'tauri-albums.png'))
                elif name == 'fling':
                    driver.execute_script("""
                      window.__benchFrameIntervals = [];
                      window.__benchFrameStart = performance.now();
                      window.__benchFrameLast = 0;
                      const e = document.querySelector('.pp-main');
                      if (e) { const end = performance.now() + arguments[0];
                        function frame(now) {
                          if (window.__benchFrameLast) window.__benchFrameIntervals.push(now - window.__benchFrameLast);
                          window.__benchFrameLast = now;
                          e.scrollTop = e.scrollTop >= e.scrollHeight - e.clientHeight ? 0 : e.scrollHeight;
                          if (now < end) requestAnimationFrame(frame);
                          else {
                            const d = window.__benchFrameIntervals.slice().sort((a,b)=>a-b);
                            const at = p => d[Math.min(d.length-1, Math.floor((d.length-1)*p))] || 0;
                            const cadence = d.length ? d.reduce((a,b)=>a+b,0)/d.length : 0;
                            window.__benchFrameSummary = { frames:d.length, rate_hz:cadence ? 1000/cadence : 0,
                              median_ms:at(.5), p95_ms:at(.95), on_time_percent:d.length ? 100*d.filter(x=>x<=cadence*1.5).length/d.length : 0 };
                          }
                        }
                        requestAnimationFrame(frame); }
                    """, request.get('duration_ms', 10000))
                elif name == 'open-now-playing':
                    driver.execute_script("window.__spectrumBenchStart={frames:window.__ppProof?.spectrum?.frames||0,draws:window.__ppProof?.spectrum?.draws||0,at:performance.now()}")
                    driver.execute_script("document.querySelector('.pp-transport__open')?.click()")
                    time.sleep(.3)
                    if not driver.execute_script("return !!document.querySelector('.pp-np')"):
                        raise RuntimeError('Now Playing did not open')
                    driver.execute_script("document.querySelector('.pp-np__controls [aria-label=Play]')?.click()")
                    if not driver.execute_script("return !!document.querySelector('.pp-np__spectrum')"):
                        raise RuntimeError('Now Playing spectrum is not visible')
                    driver.save_screenshot(str(shots / 'tauri-now-playing.png'))
                elif name == 'close-now-playing':
                    driver.execute_script("document.querySelector('.pp-np [aria-label=\"Back to library\"]')?.click()")
                    time.sleep(.2)
                    if driver.execute_script("return !!document.querySelector('.pp-np')"):
                        raise RuntimeError('Now Playing did not close')
                    elapsed, counts = driver.execute_script("""
                      const s=window.__spectrumBenchStart, x=window.__ppProof?.spectrum;
                      return s && x ? [(performance.now()-s.at)/1000,[x.frames-s.frames,x.draws-s.draws]] : [0,[0,0]];
                    """)
                    if elapsed > 60 and 'spectrum' not in toolkit_metrics:
                        toolkit_metrics['spectrum'] = {'elapsed_seconds': round(elapsed, 1),
                          'frames_received': counts[0], 'draws': counts[1],
                          'receive_fps': round(counts[0]/elapsed, 1), 'draw_fps': round(counts[1]/elapsed, 1)}
                    frame = driver.execute_script("return window.__benchFrameSummary || null")
                    if frame:
                        toolkit_metrics['fling_rAF'] = frame
                elif name == 'open-jump':
                    driver.execute_script("document.dispatchEvent(new KeyboardEvent('keydown',{key:'k',ctrlKey:true,bubbles:true}))")
                    time.sleep(.05)
                    if not driver.execute_script("return !!document.querySelector('.pp-jump[open]')"):
                        raise RuntimeError('Jump did not open')
                elif name == 'close-jump':
                    driver.execute_script("document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true})); document.querySelector('#pp-jump-dialog')?.close()")
                    time.sleep(.05)
                    if driver.execute_script("return !!document.querySelector('.pp-jump[open]')"):
                        driver.execute_script("document.querySelector('.pp-jump')?.close()")
                    if driver.execute_script("return !!document.querySelector('.pp-jump[open]')"):
                        raise RuntimeError('Jump did not close')
                elif name == 'next-cover':
                    driver.execute_script("document.querySelector('.pp-transport__controls button[aria-label*=Next]')?.click()")
                elif name == 'quit':
                    metrics_path = Path(os.environ['PP_BENCH_METRICS_PATH'])
                    metrics_path.write_text(json.dumps(toolkit_metrics, indent=2) + '\n')
                    stream.write(b'{"ok":true}\n')
                    break
                else:
                    raise ValueError('unsupported command: ' + name)
                stream.write(b'{"ok":true}\n')
            except Exception as error:
                stream.write(json.dumps({'ok': False, 'error': str(error)}).encode() + b'\n')
    finally:
        sock.close()

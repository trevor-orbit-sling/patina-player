"""WebDriver adapter exposing the shared bench protocol for the current Tauri app."""
import json
import os
import socket
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path

from selenium import webdriver
from selenium.webdriver.common.options import ArgOptions
from selenium.webdriver.support.ui import WebDriverWait

root = Path(__file__).resolve().parents[2]
binary = Path(os.environ.get('PP_BINARY', root / 'target/release/patina-player')).resolve()
if not binary.is_file():
    raise SystemExit(f'missing release binary: {binary}')
profile = Path(tempfile.mkdtemp(prefix='pp-bench-', dir='/tmp'))
for sub in ('data', 'cache', 'config', 'state', 'settings'):
    (profile / sub).mkdir(mode=0o700)
env = dict(os.environ, XDG_DATA_HOME=str(profile/'data'), XDG_CACHE_HOME=str(profile/'cache'),
           XDG_CONFIG_HOME=str(profile/'config'), XDG_STATE_HOME=str(profile/'state'),
           PATINA_CONFIG_DIR=str(profile/'settings'))
port = '17558'
native_port = '17559'
driver_log = open(profile/'driver.log', 'w')
server = subprocess.Popen(['tauri-driver', '--port', port, '--native-port', native_port], env=env,
                          stdout=driver_log, stderr=subprocess.STDOUT)
driver = None
try:
    for _ in range(100):
        try:
            urllib.request.urlopen(f'http://127.0.0.1:{port}/status', timeout=.2)
            break
        except Exception:
            if server.poll() is not None: raise SystemExit('tauri-driver exited')
            time.sleep(.1)
    options = ArgOptions(); options.set_capability('browserName', 'wry')
    options.set_capability('tauri:options', {'application': str(binary)})
    driver = webdriver.Remote(command_executor=f'http://127.0.0.1:{port}', options=options)
    driver.set_script_timeout(30)
    WebDriverWait(driver, 20).until(lambda d: d.execute_script(
        "return innerWidth > 0 && !!document.querySelector('.pp-transport, .pp-welcome')"))
    driver.execute_script("sessionStorage.setItem('pp-proof','1'); location.href='/?mock=demo'")
    time.sleep(3)
    shots = root / 'tools' / 'bench' / 'screenshots'
    shots.mkdir(exist_ok=True)
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    sock.connect(os.environ['PP_BENCH_SOCKET'])
    stream = sock.makefile('rwb', buffering=0)
    while True:
        request = json.loads(stream.readline())
        name = request['command']
        try:
            if name == 'ping': pass
            elif name == 'open-albums':
                driver.get('http://tauri.localhost/albums?mock=demo'); time.sleep(.4)
                driver.save_screenshot(str(shots / 'tauri-albums.png'))
            elif name == 'fling':
                driver.execute_script("const e=document.querySelector('.pp-main'); if(e){e.scrollTop=0; const t=performance.now()+arguments[0]; function f(){e.scrollTop=e.scrollHeight; requestAnimationFrame(()=>{e.scrollTop=0;if(performance.now()<t)f()})} f()}", request.get('duration_ms',10000))
            elif name == 'open-now-playing':
                driver.execute_script("document.querySelector('.pp-transport__open')?.click()")
                time.sleep(.4)
                if not driver.execute_script("return !!document.querySelector('.pp-np')"):
                    raise RuntimeError('Now Playing did not open')
                driver.save_screenshot(str(shots / 'tauri-now-playing.png'))
            elif name == 'close-now-playing':
                driver.execute_script("document.querySelector('.pp-np [aria-label=\"Back to library\"]')?.click()")
            elif name == 'open-jump': driver.execute_script("document.dispatchEvent(new KeyboardEvent('keydown',{key:'k',ctrlKey:true,bubbles:true}))")
            elif name == 'close-jump': driver.execute_script("document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true})); document.querySelector('#pp-jump-dialog')?.close()")
            elif name == 'next-cover': driver.execute_script("document.querySelector('[data-act=next]')?.click()")
            elif name == 'quit':
                stream.write(b'{"ok":true}\n'); break
            else: raise ValueError('unsupported command: '+name)
            stream.write(b'{"ok":true}\n')
        except Exception as error:
            stream.write(json.dumps({'ok':False,'error':str(error)}).encode()+b'\n')
finally:
    if driver:
        driver.quit()
    server.terminate(); server.wait(timeout=5); driver_log.close()

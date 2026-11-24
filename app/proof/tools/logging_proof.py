"""Run only under headless.sh with isolated XDG dirs and the local Navidrome."""
import fcntl, json, os, socket, subprocess, time, urllib.request, zipfile
from pathlib import Path
from selenium import webdriver
from selenium.webdriver.common.options import ArgOptions

assert os.environ.get('PP_HEADLESS') == '1'
root = Path(os.environ['PP_LOG_PROOF']).resolve()
root.mkdir(parents=True, exist_ok=True)
lock = open(root.parent / 'driver.lock', 'w')
fcntl.flock(lock, fcntl.LOCK_EX)
for name in ('config', 'cache', 'state', 'data'):
    (root / name).mkdir(exist_ok=True)
    os.environ['XDG_' + name.upper() + '_HOME'] = str(root / name)
os.environ['PATINA_CONFIG_DIR'] = str(root / 'config' / 'app')
os.environ['PATINA_LOG'] = 'debug'
binary = Path(os.environ['PP_BINARY']).resolve()
keyring_output = open(root / 'keyring.txt', 'w')
keyring = subprocess.Popen(['/usr/libexec/oo7-daemon', '--login'], env=os.environ, stdin=subprocess.PIPE, stdout=keyring_output, stderr=subprocess.STDOUT)
keyring.stdin.write(b'proof-only-keyring\n')
keyring.stdin.close()
time.sleep(1.5)
assert keyring.poll() is None, 'private keyring failed to start'
output = open(root / 'driver.txt', 'w')
def free_port():
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        return sock.getsockname()[1]
port, native_port = free_port(), free_port()
while native_port == port: native_port = free_port()
server = subprocess.Popen(['tauri-driver', '--port', str(port), '--native-port', str(native_port)], env=os.environ, stdout=output, stderr=subprocess.STDOUT)
try:
    for _ in range(100):
        try:
            assert server.poll() is None, 'private tauri-driver exited'
            urllib.request.urlopen(f'http://127.0.0.1:{port}/status', timeout=.5)
            break
        except (OSError, urllib.error.URLError): time.sleep(.1)
    options = ArgOptions()
    options.set_capability('browserName', 'wry')
    options.set_capability('tauri:options', {'application': str(binary)})
    driver = webdriver.Remote(command_executor=f'http://127.0.0.1:{port}', options=options)
    driver.set_script_timeout(120)
    try:
        for _ in range(120):
            if driver.execute_script('return !!window.__TAURI_INTERNALS__'): break
            time.sleep(.25)
        def invoke(command, args):
            return driver.execute_async_script('const done=arguments[arguments.length-1]; window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1]).then(x=>done({ok:x})).catch(e=>done({error:e}));', command, args)
        result = invoke('server_test', {'input': {'url':'http://127.0.0.1:4533', 'username':'admin', 'password':'patina-dev-only', 'allowPlainHttp':True}})
        assert 'ok' in result, result
        print('server_test:', json.dumps(result))
        result = invoke('server_save', {'input': {'name':'Local proof', 'url':'http://127.0.0.1:4533', 'username':'admin', 'password':'patina-dev-only', 'allowPlainHttp':True}})
        assert 'ok' in result, result
        for _ in range(90):
            state = invoke('library_sync_status', {}).get('ok', {})
            if state.get('status') in ('Complete', 'Error', 'complete', 'error'): break
            time.sleep(1)
        print('sync_status:', json.dumps(state), 'load1:', os.getloadavg()[0])
        marker = 'http://127.0.0.1:4533/rest/ping.view?u=admin&t=proof-token-91b&s=proof-salt-82c&p=patina-dev-only&apiKey=proof-api-key&c=patina-player'
        driver.execute_script('console.warn(arguments[0]); Promise.reject(new Error(arguments[0]));', marker)
        time.sleep(1)
        snapshot = invoke('diagnostics_snapshot', {})
        print('snapshot:', json.dumps(snapshot), 'load1:', os.getloadavg()[0])
        bundle = root / 'debug-bundle.zip'
        result = invoke('debug_bundle_export', {'path':str(bundle)})
        assert 'ok' in result, result
        print('bundle:', bundle)
        with zipfile.ZipFile(bundle) as archive:
            data = b'\n'.join(archive.read(n) for n in archive.namelist())
            for secret in (b'patina-dev-only', b'proof-token-91b', b'proof-salt-82c', b'proof-api-key'):
                hits = data.count(secret)
                print(secret.decode(), 'hits:', hits)
                assert hits == 0
        driver.save_screenshot(str(root / 'window.png'))
    finally:
        driver.quit()
finally:
    server.terminate()
    server.wait(timeout=10)
    output.close()
    keyring.terminate()
    keyring.wait(timeout=10)
    keyring_output.close()

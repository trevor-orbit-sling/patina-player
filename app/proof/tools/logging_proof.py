"""Run only under headless.sh with isolated XDG dirs and the local Navidrome."""
import json, os, subprocess, time, urllib.request
from pathlib import Path
from selenium import webdriver
from selenium.webdriver.common.options import ArgOptions

assert os.environ.get('PP_HEADLESS') == '1'
root = Path(os.environ['PP_LOG_PROOF']).resolve()
root.mkdir(parents=True, exist_ok=True)
for name in ('config', 'cache', 'state', 'data'):
    (root / name).mkdir(exist_ok=True)
    os.environ['XDG_' + name.upper() + '_HOME'] = str(root / name)
os.environ['PATINA_CONFIG_DIR'] = str(root / 'config' / 'app')
os.environ['PATINA_LOG'] = 'debug'
binary = Path(os.environ['PP_BINARY']).resolve()
output = open(root / 'driver.txt', 'w')
server = subprocess.Popen(['tauri-driver'], env=os.environ, stdout=output, stderr=subprocess.STDOUT)
try:
    for _ in range(100):
        try:
            urllib.request.urlopen('http://127.0.0.1:4444/status', timeout=.5)
            break
        except Exception: time.sleep(.1)
    options = ArgOptions()
    options.set_capability('browserName', 'wry')
    options.set_capability('tauri:options', {'application': str(binary)})
    driver = webdriver.Remote(command_executor='http://127.0.0.1:4444', options=options)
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
        marker = 'http://127.0.0.1:4533/rest/ping.view?u=admin&t=proof-token-91b&s=proof-salt-82c&p=patina-dev-only&apiKey=proof-api-key&c=patina-player'
        driver.execute_script('console.warn(arguments[0]); Promise.reject(new Error(arguments[0]));', marker)
        time.sleep(1)
        snapshot = invoke('diagnostics_snapshot', {})
        print('snapshot:', json.dumps(snapshot))
        bundle = root / 'debug-bundle.zip'
        result = invoke('debug_bundle_export', {'path':str(bundle)})
        assert 'ok' in result, result
        print('bundle:', bundle)
        driver.save_screenshot(str(root / 'window.png'))
    finally:
        driver.quit()
finally:
    server.terminate()
    server.wait(timeout=10)
    output.close()

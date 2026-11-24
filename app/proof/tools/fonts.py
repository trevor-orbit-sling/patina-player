"""Prove lazy bundled font loading and live font switching in the real WebKitGTK window.

Run: PP_BINARY=target/debug/patina-player app/proof/tools/headless.sh \
     uv run --with selenium --with pillow python app/proof/tools/fonts.py
"""
import contextlib
import os
import socket
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path
from selenium import webdriver
from selenium.webdriver.common.options import ArgOptions
from selenium.webdriver.support.ui import Select

ROOT = Path(__file__).resolve().parents[3]
OUTPUT = ROOT / "app" / "proof" / "fonts"
OUTPUT.mkdir(parents=True, exist_ok=True)
BINARY = Path(os.environ.get("PP_BINARY", ROOT / "target/debug/patina-player")).resolve()
assert os.environ.get("PP_HEADLESS") == "1", "run only through headless.sh"

fonts = [
    ("inter", "Inter", "Inter Variable"),
    ("roboto-flex", "Roboto Flex", "Roboto Flex Variable"),
    ("lora", "Lora", "Lora Variable"),
    ("jetbrains-mono", "JetBrains Mono", "JetBrains Mono Variable"),
]

def js(driver, script, *args):
    return driver.execute_script(script, *args)

def wait(driver, script, *args, timeout=15):
    end = time.time() + timeout
    while time.time() < end:
        value = js(driver, script, *args)
        if value:
            return value
        time.sleep(0.05)
    raise TimeoutError(script)

def faces(driver):
    return js(driver, "return [...document.fonts].map(f => [f.family, f.status])")

profile = Path(tempfile.mkdtemp(prefix="pp-font-proof-"))
for name in ("data", "cache", "config", "settings"):
    (profile / name).mkdir()

def free_pair():
    for port in range(39000, 59000, 2):
        with contextlib.ExitStack() as stack:
            try:
                for candidate in (port, port + 1):
                    sock = stack.enter_context(socket.socket())
                    sock.bind(("127.0.0.1", candidate))
                return port
            except OSError:
                continue
    raise RuntimeError("no free WebDriver port pair")

port = free_pair()
env = dict(os.environ, PATINA_CONFIG_DIR=str(profile / "settings"))
for key, directory in (("XDG_DATA_HOME", "data"), ("XDG_CACHE_HOME", "cache"), ("XDG_CONFIG_HOME", "config")):
    env[key] = str(profile / directory)
log = open(OUTPUT / "driver.txt", "w")
server = subprocess.Popen(["tauri-driver", "--port", str(port), "--native-port", str(port + 1)], env=env, stdout=log, stderr=subprocess.STDOUT)
driver = None
try:
    for _ in range(100):
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{port}/status", timeout=0.5)
            break
        except Exception:
            time.sleep(0.1)
    options = ArgOptions()
    options.set_capability("browserName", "wry")
    options.set_capability("tauri:options", {"application": str(BINARY)})
    driver = webdriver.Remote(command_executor=f"http://127.0.0.1:{port}", options=options)
    driver.set_window_size(1280, 800)
    wait(driver, "return !!document.querySelector('.pp-transport, .pp-welcome')")
    js(driver, "sessionStorage.setItem('pp-proof', '1'); location.href='/?mock=demo'")
    wait(driver, "return !!document.querySelector('.pp-transport') && document.readyState === 'complete'")
    time.sleep(0.5)
    js(driver, "const a = document.createElement('a'); a.href = '/settings'; document.body.append(a); a.click(); a.remove()")
    wait(driver, "return !!document.querySelector('select[aria-label=Font]')")
    Select(driver.find_element("css selector", 'select[aria-label="Font"]')).select_by_value("system")
    time.sleep(0.5)
    initial = faces(driver)
    lines = ["Live font switching and lazy font assets in Tauri/WebKitGTK",
             f"system default initial bundled FontFace entries: {initial}",
             "WebKitGTK does not expose font downloads in PerformanceResourceTiming; FontFaceSet is the asset-load proof."]
    assert not initial, f"default font unexpectedly registered bundled faces: {initial}"

    for value, label, face in fonts:
        before = {family for family, _ in faces(driver)}
        Select(driver.find_element("css selector", 'select[aria-label="Font"]')).select_by_value(value)
        wait(driver, "return document.documentElement.style.getPropertyValue('--pp-font-ui') === arguments[0]", f"var(--pp-font-{value})")
        face_state = faces(driver)
        added = [(family, status) for family, status in face_state if family not in before]
        assert added and all(family == face for family, _ in added) and any(status == "loaded" for _, status in added), f"{label}: selected font asset state was {added}; full state={face_state}"
        js(driver, "document.querySelector('.font-sample').scrollIntoView({block: 'center'})")
        time.sleep(0.2)
        path = OUTPUT / f"font-{value}.png"
        driver.save_screenshot(str(path))
        lines.append(f"{label}: selected face={face}; newly loaded FontFace assets={added}; screenshot={path}")
    lines.append(f"temporary app profile left in place: {profile}")
    (OUTPUT / "assets.txt").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
finally:
    if driver:
        with contextlib.suppress(Exception):
            driver.quit()
    server.terminate()
    server.wait(timeout=5)
    log.close()

"""Drive the real Patina Player window (WebKitGTK inside Tauri) over WebDriver.

tauri-driver starts the app binary under WebKitWebDriver, so every script here runs against the
same engine and the same build a user gets. Nothing here uses Chromium.

Usage from another script:
    with app(layout="appmenu:minimize,maximize,close") as d: ...
"""
import contextlib, os, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

from selenium import webdriver
from selenium.webdriver.common.options import ArgOptions

from private_profile import profile_environment, require_headless, webdriver_ports

ROOT = Path(__file__).resolve().parents[3]
PROOF = Path(__file__).resolve().parents[1]
BINARY = Path(os.environ.get("PP_BINARY", ROOT / "target/debug/patina-player"))


@contextlib.contextmanager
def app(layout=None, config_dir=None, log=None, size=None):
    require_headless()
    scratch = Path(config_dir or tempfile.mkdtemp(prefix="pp-proof-config-", dir="/tmp"))
    env = profile_environment(scratch)
    timing = PROOF / "scratch-timing.log"
    timing.unlink(missing_ok=True)
    env.update(PATINA_CONFIG_DIR=str(scratch), PATINA_LOG_THEME=str(timing))
    if layout:
        env["PATINA_BUTTON_LAYOUT"] = layout
    port, native_port = webdriver_ports()
    endpoint = f"http://127.0.0.1:{port}"
    out = open(log or PROOF / "scratch-driver.log", "w")
    server = subprocess.Popen(["tauri-driver", "--port", port, "--native-port", native_port],
                              env=env, stdout=out, stderr=subprocess.STDOUT)
    try:
        for _ in range(50):
            if server.poll() is not None:
                raise RuntimeError(f"Private WebDriver exited. See {out.name}")
            try:
                urllib.request.urlopen(f"{endpoint}/status", timeout=0.5)
                break
            except Exception:
                time.sleep(0.1)
        options = ArgOptions()
        options.set_capability("browserName", "wry")
        options.set_capability("tauri:options", {"application": str(BINARY)})
        driver = webdriver.Remote(command_executor=endpoint, options=options)
        try:
            wait(driver, "return !!document.querySelector('.pp-transport .pp-play') && innerWidth > 0")
            if size:
                resize(driver, *size)
            time.sleep(0.4)
            yield driver
        finally:
            with contextlib.suppress(Exception):
                driver.quit()
    finally:
        server.terminate()
        server.wait(timeout=5)
        out.close()


def wait(driver, script, timeout=10.0, *args):
    end = time.time() + timeout
    while time.time() < end:
        value = driver.execute_script(script, *args)
        if value:
            return value
        time.sleep(0.05)
    raise TimeoutError(script)


_input_sessions = []


def give_keyboard_focus(driver):
    """Headless Mutter does not focus a new window by itself, and WebKit only matches :focus in a
    focused window. Click once on empty sidebar space with the virtual pointer, then press Tab: the
    first real key press is what gives the seat a keyboard and the window its focus."""
    assert os.environ.get("PP_HEADLESS") == "1"
    pointer = subprocess.Popen(["/usr/bin/python3", str(Path(__file__).parent / "mutter_input.py")], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    def send(command):
        pointer.stdin.write(command + "\n"); pointer.stdin.flush(); pointer.stdout.readline()
    pointer.stdout.readline()
    js(driver, "window.__ppSeen = 0; addEventListener('mousemove', () => (window.__ppSeen = performance.now()), true)")
    send("move -6000 -6000")
    found = False
    for _ in range(12):
        for _ in range(19):
            send("move 100 0"); time.sleep(0.03)
            if js(driver, "return window.__ppSeen > 0"):
                found = True; break
        if found: break
        send("move -1900 100")
    send("move 40 560"); send("down"); time.sleep(0.05); send("up"); time.sleep(0.3)  # empty sidebar space
    for _ in range(3):
        send("key 15"); time.sleep(0.3)  # Tab
        if js(driver, "return document.hasFocus()"):
            break
    # Keep the input session open: when it stops, Mutter removes the virtual keyboard and the window
    # loses focus again. It ends with this script.
    _input_sessions.append(pointer)
    return bool(js(driver, "return document.hasFocus()"))


def resize(driver, width, height):
    """Wayland resizes are asynchronous: wait until the page has the new size, then let layout settle."""
    driver.set_window_size(width, height)
    wait(driver, "return innerWidth === arguments[0] && innerHeight === arguments[1]", 10.0, width, height)
    time.sleep(0.5)


def js(driver, script, *args):
    return driver.execute_script(script, *args)


def click(driver, selector):
    """A real WebDriver click: pointer events at the element's centre, not element.click()."""
    from selenium.webdriver.common.by import By
    driver.find_element(By.CSS_SELECTOR, selector).click()


def goto(driver, path):
    js(driver, "document.querySelector(`.pp-sidebar a[href='${arguments[0]}']`).click()", path)
    time.sleep(0.25)


def role(driver, name):
    return js(driver, "return getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-' + arguments[0]).trim()", name)


def settle(driver, ms=450):
    """Let the 320 ms colour cross-fade finish before reading or shooting."""
    time.sleep(ms / 1000)


def shot(driver, name):
    """The webview's own render of the window (WebKitGTK). With decorations off this is the whole window."""
    path = PROOF / name
    driver.save_screenshot(str(path))
    return path


if __name__ == "__main__":
    with app() as d:
        print("title:", d.title)
        print("mode:", js(d, "return document.documentElement.dataset.ppMode"), "primary:", role(d, "primary"))
        print("ua:", js(d, "return navigator.userAgent"))
        print(shot(d, "smoke.png"))
        time.sleep(float(sys.argv[1]) if len(sys.argv) > 1 else 0)

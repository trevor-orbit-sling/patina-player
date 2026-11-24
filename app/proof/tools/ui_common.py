"""Shared pieces for the roadmap 1.1/1.3/1.4/1.6 proof scripts (ui_*.py).

Everything runs the release binary in the private headless compositor (headless.sh). The app's data,
cache and config all point at one scratch folder under /tmp, so a run never reads or writes the real
profile, and a "restart" test can reuse the folder. Nothing here deletes anything: scratch folders
are left in place and their path is printed.
"""
import contextlib, os, subprocess, sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
assert os.environ.get("PP_HEADLESS") == "1", "run this through app/proof/tools/headless.sh"
import drive
from drive import BINARY, PROOF, js, resize, settle, wait  # noqa: F401


def give_keyboard_focus(d):
    """drive.give_keyboard_focus clicks in the sidebar to focus the window. Put the app back where it was after."""
    here = js(d, "return location.pathname + location.search")
    focused = drive.give_keyboard_focus(d)
    if js(d, "return location.pathname + location.search") != here:
        js(d, "history.back()"); time.sleep(0.5)
    # In a 600 px tall window that click lands on the transport bar's track button and opens Now Playing.
    if js(d, "const back = document.querySelector('.pp-np [aria-label=\"Back to library\"]'); if (back) back.click(); return !!back"):
        time.sleep(0.3)
    js(d, "document.activeElement && document.activeElement.blur()")
    return focused
from selenium.webdriver.common.action_chains import ActionChains
from selenium.webdriver.common.keys import Keys  # noqa: F401

SHOTS = PROOF / "ui"
SHOTS.mkdir(exist_ok=True)

HOOK = """
window.__ppErrors = window.__ppErrors || [];
if (!window.__ppHooked) { window.__ppHooked = 1;
  addEventListener('error', (e) => __ppErrors.push(String(e.message)));
  addEventListener('unhandledrejection', (e) => __ppErrors.push(String(e.reason && e.reason.message || e.reason)));
  const original = console.error; console.error = (...a) => { __ppErrors.push('console.error: ' + a.map(String).join(' ').slice(0, 300)); original(...a); };
}"""


def scratch(prefix="pp-ui-proof-"):
    return Path(tempfile.mkdtemp(prefix=prefix))


@contextlib.contextmanager
def app(profile=None, size=(1280, 800), scenario=None, proof=True, mock=True):
    """The release window with its own profile folder. `scenario` is a mock scenario name."""
    profile = Path(profile or scratch())
    for name in ("data", "cache", "config", "settings"):
        (profile / name).mkdir(exist_ok=True)
    os.environ.update(XDG_DATA_HOME=str(profile / "data"), XDG_CACHE_HOME=str(profile / "cache"), XDG_CONFIG_HOME=str(profile / "config"))
    # config_dir is always given, so drive.app never takes its own clean-up branch.
    with launch(profile / "settings", size) as d:
        d.set_script_timeout(90)
        d.profile = profile
        if mock:
            # Since the wiring round the app talks to the real backend unless the address says ?mock.
            js(d, "if (arguments[0]) sessionStorage.setItem('pp-proof', '1'); location.href = '/?mock=' + (arguments[1] || 'demo')", proof, scenario)
            if scenario != "firstrun":
                wait(d, "return !!document.querySelector('.pp-transport') && document.readyState === 'complete' && !!document.querySelector('.pp-main:not([aria-busy])')", 15)
            time.sleep(0.5 if scenario != "slow" else 0.1)
        js(d, HOOK)
        yield d


@contextlib.contextmanager
def launch(config_dir, size):
    """drive.app, except that it also accepts the first-run card as "the window is up": with the
    real backend and an empty profile there is no transport bar to wait for."""
    import urllib.request
    from selenium import webdriver
    from selenium.webdriver.common.options import ArgOptions
    timing = PROOF / "scratch-timing.log"
    env = dict(os.environ, PATINA_CONFIG_DIR=str(config_dir), PATINA_LOG_THEME=str(timing))
    out = open(PROOF / "scratch-ui-driver.log", "w")
    # Several agents run proofs on this machine at once and the default port is shared: PP_DRIVER_PORT gives a run its own.
    port = int(os.environ.get("PP_DRIVER_PORT", "4444"))
    server = subprocess.Popen(["tauri-driver", "--port", str(port), "--native-port", str(port + 1)], env=env, stdout=out, stderr=subprocess.STDOUT)
    try:
        for _ in range(50):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{port}/status", timeout=0.5); break
            except Exception:
                time.sleep(0.1)
        options = ArgOptions()
        options.set_capability("browserName", "wry")
        options.set_capability("tauri:options", {"application": str(BINARY)})
        driver = webdriver.Remote(command_executor=f"http://127.0.0.1:{port}", options=options)
        try:
            wait(driver, "return innerWidth > 0 && !!document.querySelector('.pp-transport, .pp-welcome')", 20)
            if size: resize(driver, *size)
            time.sleep(0.4)
            yield driver
        finally:
            with contextlib.suppress(Exception):
                driver.quit()
    finally:
        server.terminate(); server.wait(timeout=5); out.close()


def go(d, path, pause=0.35):
    """Client-side navigation, the way a link does it."""
    js(d, "const a = document.createElement('a'); a.href = arguments[0]; document.body.append(a); a.click(); a.remove();", path)
    time.sleep(pause)


def keys(d, *k, pause=0.06):
    ActionChains(d).send_keys(*k).perform(); time.sleep(pause)


def chord(d, modifier, key, pause=0.2):
    ActionChains(d).key_down(modifier).send_keys(key).key_up(modifier).perform(); time.sleep(pause)


def shot(d, name):
    path = SHOTS / name
    d.save_screenshot(str(path))
    return path


def errors(d):
    return js(d, "return window.__ppErrors || []")


class Log:
    """PASS / FAIL / INFO lines, printed as they happen and written to a tracked text file at the end."""
    def __init__(self, name, title):
        self.path, self.lines, self.failures = PROOF / name, [title, ""], 0
        print(title, flush=True)
    def section(self, title):
        self.lines += ["", title]; print("\n" + title, flush=True)
    def note(self, ok, text):
        if ok is not None: self.failures += not ok
        self.lines.append(f"{'INFO' if ok is None else 'PASS' if ok else 'FAIL'}  {text}"); print(self.lines[-1], flush=True)
        return ok
    def raw(self, text):
        self.lines.append(text); print(text, flush=True)
    def done(self):
        self.note(None, f"{self.failures} failures")
        self.path.write_text("\n".join(self.lines) + "\n")
        return 1 if self.failures else 0


class Mouse:
    """The compositor's own pointer (ui_pointer.py), steered to page coordinates by feedback: move,
    read where the page saw the pointer, correct. This is the input a hand on a mouse produces, which
    WebDriver's synthesised pointer is not (after a right-click WebKitWebDriver stops sending
    pointerdown for the left button)."""
    LEFT, RIGHT = 272, 273

    def __init__(self, d):
        self.d = d
        self.p = subprocess.Popen(["/usr/bin/python3", str(Path(__file__).parent / "ui_pointer.py")], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.p.stdout.readline()
        self.track()

    def track(self):
        js(self.d, "if (!window.__ppPtrOn) { window.__ppPtrOn = 1; window.__ppPtr = null; window.__ppPtrN = 0; addEventListener('pointermove', (e) => { window.__ppPtr = [e.clientX, e.clientY]; window.__ppPtrN++; }, true); }")

    def send(self, command):
        self.p.stdin.write(command + "\n"); self.p.stdin.flush(); self.p.stdout.readline()

    def seen(self):
        return js(self.d, "return window.__ppPtrN")

    def nudge(self):
        """Wiggle the real pointer; True once the page reports it."""
        before = self.seen()
        self.send("move 2 2"); self.send("move -2 -2")
        for _ in range(12):
            time.sleep(0.03)
            if self.seen() > before:
                time.sleep(0.03); return True
        return False

    def home(self):
        """Find the window again from the screen's corner, the way drive.give_keyboard_focus does."""
        self.send("move -6000 -6000")
        for _ in range(16):
            for _ in range(24):
                self.send("move 80 0")
                if self.nudge(): return
            self.send("move -1920 80")
        raise AssertionError("the page is not seeing the compositor's pointer anywhere on the screen")

    def where(self):
        """Where the page sees the real pointer. WebDriver's simulated pointer also fires pointermove,
        so a position is only trusted once a wiggle of ours has been seen. If the pointer has left
        the window (a headless session gives no other way to tell), find the window again."""
        if not self.nudge() and not self.nudge():
            self.home()
        return js(self.d, "return window.__ppPtr")

    def to(self, x, y):
        self.track()
        for _ in range(40):
            at = self.where()
            dx, dy = x - at[0], y - at[1]
            if abs(dx) <= 1 and abs(dy) <= 1: return True
            # Bounded steps, each one checked: a long blind jump is how a pointer gets lost.
            step = max(abs(dx), abs(dy)) / 160
            if step > 1: dx, dy = dx / step, dy / step
            self.send(f"move {dx} {dy}"); time.sleep(0.03)
        self.d.save_screenshot(str(SHOTS / "pointer-lost.png"))
        raise AssertionError(f"pointer did not reach {x},{y}: {js(self.d, 'return window.__ppPtr')}")

    def centre(self, element, dx=0, dy=0):
        r = js(self.d, "const r = arguments[0].getBoundingClientRect(); return [r.x, r.y, r.width, r.height]", element)
        return r[0] + r[2] / 2 + dx, r[1] + r[3] / 2 + dy

    def over(self, element, dx=0, dy=0):
        self.to(*self.centre(element, dx, dy))

    def down(self, button=LEFT): self.send(f"button {button} 1"); time.sleep(0.05)
    def up(self, button=LEFT): self.send(f"button {button} 0"); time.sleep(0.05)

    def click(self, element, button=LEFT, dx=0, dy=0, pause=0.25):
        self.over(element, dx, dy); self.down(button); self.up(button); time.sleep(pause)

    def double(self, element, pause=0.4):
        self.over(element); self.down(); self.up(); time.sleep(0.06); self.down(); self.up(); time.sleep(pause)

    def glide(self, x, y, steps=6):
        """Move in steps, the way a drag is drawn, so the page sees the path and not just its end."""
        at = js(self.d, "return window.__ppPtr")
        for i in range(1, steps + 1):
            self.to(at[0] + (x - at[0]) * i / steps, at[1] + (y - at[1]) * i / steps)

    def drag(self, source, target, sdx=0, sdy=0, tdx=0, tdy=0, hold=None):
        self.over(source, sdx, sdy); self.down()
        self.glide(*self.centre(source, sdx + 10, sdy + 8), steps=2)
        self.glide(*self.centre(target, tdx, tdy))
        time.sleep(0.2)
        if hold: hold()
        self.up(); time.sleep(0.35)

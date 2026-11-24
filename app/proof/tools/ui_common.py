"""Shared pieces for the roadmap 1.1/1.3/1.4/1.6 proof scripts (ui_*.py).

Everything runs the release binary in the private headless compositor (headless.sh). The app's data,
cache and config all point at one scratch folder under /tmp, so a run never reads or writes the real
profile, and a "restart" test can reuse the folder. Nothing here deletes anything: scratch folders
are left in place and their path is printed.
"""
import contextlib, os, sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
assert os.environ.get("PP_HEADLESS") == "1", "run this through app/proof/tools/headless.sh"
import drive
from drive import BINARY, PROOF, give_keyboard_focus, js, resize, settle, wait  # noqa: F401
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
def app(profile=None, size=(1280, 800), scenario=None, proof=True):
    """The release window with its own profile folder. `scenario` is a mock scenario name."""
    profile = Path(profile or scratch())
    for name in ("data", "cache", "config", "settings"):
        (profile / name).mkdir(exist_ok=True)
    os.environ.update(XDG_DATA_HOME=str(profile / "data"), XDG_CACHE_HOME=str(profile / "cache"), XDG_CONFIG_HOME=str(profile / "config"))
    # config_dir is always given, so drive.app never takes its own clean-up branch.
    with drive.app(config_dir=profile / "settings", size=size, log=PROOF / "scratch-ui-driver.log") as d:
        d.set_script_timeout(90)
        d.profile = profile
        if proof or scenario:
            js(d, "if (arguments[0]) sessionStorage.setItem('pp-proof', '1'); if (arguments[1]) sessionStorage.setItem('pp-mock-scenario', arguments[1]); location.href = '/'", proof, scenario)
            if scenario != "firstrun":
                wait(d, "return !!document.querySelector('.pp-transport') && document.readyState === 'complete' && !!document.querySelector('.pp-main:not([aria-busy])')", 15)
            time.sleep(0.5 if scenario != "slow" else 0.1)
        js(d, HOOK)
        yield d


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

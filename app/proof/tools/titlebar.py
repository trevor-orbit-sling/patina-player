"""Prove the integrated title bar with real compositor pointer input: drag, double-click to maximise,
edge resize, and the minimise / maximise / close buttons, plus button placement per layout string.

Runs only inside the private headless GNOME compositor (Mutter 51, the same compositor as the
desktop), with a virtual pointer from Mutter's RemoteDesktop service. A Wayland client cannot read
its own position, so the drag is proved from the pointer: during a compositor move the window
travels with the pointer, so afterwards the pointer is still over the same spot of the window.
If the drag had not happened the pointer would have moved across the window instead.

Run:  app/proof/tools/headless.sh uv run --with selenium python app/proof/tools/titlebar.py
"""
import os, subprocess, sys, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
from drive import PROOF, app, js, resize, shot
assert os.environ.get("PP_HEADLESS") == "1", "run this through headless.sh"

lines, failures = [], 0
def note(ok, text):
    global failures
    if ok is not None: failures += not ok
    lines.append(f"{'INFO' if ok is None else 'PASS' if ok else 'FAIL'}  {text}"); print(lines[-1], flush=True)

pointer = subprocess.Popen(["/usr/bin/python3", str(Path(__file__).parent / "mutter_input.py")], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
assert pointer.stdout.readline().strip() == "ok"
def send(command):
    pointer.stdin.write(command + "\n"); pointer.stdin.flush(); assert pointer.stdout.readline().strip() == "ok"

TRACK = "if (!window.__ppMouse) { window.__ppMouse = null; addEventListener('mousemove', (e) => (window.__ppMouse = [e.clientX, e.clientY, performance.now()]), true); }"
def where(d, fresh_ms=400):
    return js(d, "return window.__ppMouse && performance.now() - window.__ppMouse[2] < arguments[0] ? window.__ppMouse.slice(0, 2) : null", fresh_ms)
def nudge(d):
    send("move 1 0"); time.sleep(0.06); send("move -1 0"); time.sleep(0.08)
    return where(d)
def find(d):
    """Bring the pointer over the window: park it at the top-left of the monitor, then sweep."""
    if nudge(d) is not None:
        return True
    send("move -6000 -6000"); time.sleep(0.1)
    for row in range(12):
        for _ in range(19):
            send("move 100 0"); time.sleep(0.03)
            if where(d) is not None:
                return True
        send("move -1900 100"); time.sleep(0.03)
    return False
def move_to(d, x, y):
    """Closed loop: the page reports where the pointer is, the virtual pointer closes the gap."""
    for _ in range(40):
        at = nudge(d)
        if at is None and find(d):
            at = nudge(d)
        if at is None:
            raise RuntimeError("the pointer is not over the window")
        dx, dy = x - at[0], y - at[1]
        if abs(dx) <= 1 and abs(dy) <= 1:
            return at
        send(f"move {dx} {dy}"); time.sleep(0.08)
    raise RuntimeError(f"could not reach {x},{y}")
def centre(d, selector):
    return js(d, "const r = document.querySelector(arguments[0]).getBoundingClientRect(); return [Math.round(r.left + r.width / 2), Math.round(r.top + r.height / 2)]", selector)
def maximized(d):
    return d.execute_async_script("const done = arguments[0]; window.__TAURI_INTERNALS__.invoke('plugin:window|is_maximized', { label: 'main' }).then(done, (e) => done('error ' + e))")
def click(n=1):
    for _ in range(n):
        send("down"); time.sleep(0.04); send("up"); time.sleep(0.07)
def size(d):
    return js(d, "return [innerWidth, innerHeight]")

FULL = "appmenu:minimize,maximize,close"
with app(layout=FULL, size=(1280, 800)) as d:
    js(d, TRACK)
    note(None, f"compositor: {subprocess.run(['mutter', '--version'], capture_output=True, text=True).stdout.strip()} headless, virtual monitor {os.environ.get('PP_HEADLESS_SIZE')}; engine {js(d, 'return navigator.userAgent')}")
    note(js(d, "return document.querySelector('.pp-queue__head .pp-winctl') !== null && [...document.querySelectorAll('.pp-winctl button')].map((b) => b.getAttribute('aria-label')).join() === 'Minimise,Maximise,Close'"),
         f"layout '{FULL}': Minimise, Maximise, Close in that order at the top-right corner (queue head, since the queue is docked)")

    # --- drag ---------------------------------------------------------------------------------
    spot = js(d, "const h = document.querySelector('.pp-headerbar__start').getBoundingClientRect(); const j = document.querySelector('.pp-jumpfield').getBoundingClientRect(); return [Math.round((h.right + j.left) / 2), Math.round(h.top + h.height / 2)]")
    under = js(d, "const e = document.elementFromPoint(arguments[0], arguments[1]); return e.className + ' drag-region=' + e.closest('[data-tauri-drag-region]')?.dataset.tauriDragRegion", *spot)
    note(find(d), f"virtual pointer found the window; the page sees it at {nudge(d)}")
    start = move_to(d, *spot)
    send("down"); time.sleep(0.1)
    for _ in range(10):
        send("move 20 12"); time.sleep(0.03)
    send("up"); time.sleep(0.25)
    after = nudge(d)
    moved_with = after is not None and abs(after[0] - start[0]) <= 3 and abs(after[1] - start[1]) <= 3
    note(moved_with, f"drag: pressed on empty header bar at {start} ({under}), moved the pointer by +200,+120 and released. "
                     f"The pointer is now over window point {after}: the window travelled with it (without a drag it would read about [{start[0] + 200}, {start[1] + 120}])")
    # control: the same motion without a press moves the pointer across the window
    for _ in range(10):
        send("move 20 12"); time.sleep(0.02)
    control = nudge(d)
    note(control is not None and abs(control[0] - (start[0] + 200)) <= 3 and abs(control[1] - (start[1] + 120)) <= 3,
         f"control: the same +200,+120 motion with no button held moved the pointer across the window to {control}, so the page does see pointer travel when the window stays put")
    # dragging from a button must not move the window
    back = move_to(d, *centre(d, ".pp-headerbar [aria-label='Back']"))
    send("down"); time.sleep(0.1)
    for _ in range(5):
        send("move 20 12"); time.sleep(0.03)
    send("up"); time.sleep(0.2)
    over = nudge(d)
    note(over is not None and abs(over[0] - (back[0] + 100)) <= 3, f"controls are not drag handles: the same press-and-move starting on the Back button left the window where it was (pointer went {back} -> {over})")

    # --- double-click maximises ---------------------------------------------------------------
    before = size(d)
    move_to(d, *spot); click(2); time.sleep(0.6)
    big, is_max = size(d), maximized(d)
    label = js(d, "return document.querySelector('.pp-winctl button:nth-child(2)').getAttribute('aria-label')")
    note(is_max is True and big[0] > before[0], f"double-click on the header bar: window went {before} -> {big}, isMaximized={is_max}, the middle button now reads '{label}'")
    shot(d, "titlebar-maximised.png")
    find(d); spot2 = js(d, "const h = document.querySelector('.pp-headerbar__start').getBoundingClientRect(); const j = document.querySelector('.pp-jumpfield').getBoundingClientRect(); return [Math.round((h.right + j.left) / 2), Math.round(h.top + h.height / 2)]")
    move_to(d, *spot2); click(2); time.sleep(0.6)
    note(maximized(d) is False and size(d) == before, f"double-click again: restored to {size(d)}, isMaximized={maximized(d)}")

    # --- resize edges -------------------------------------------------------------------------
    # Inside the resize border the shell takes the pointer, so the page stops seeing it. Aim from
    # 40 px inside the window, then travel the last stretch blind.
    def grab_edge(dx, dy):
        w, h = size(d)
        inner = (w - 42 if dx else w // 2, h - 42 if dy else h // 2)
        move_to(d, *inner)
        send(f"move {40 if dx else 0} {40 if dy else 0}"); time.sleep(0.15)
        return [inner[0] + (40 if dx else 0), inner[1] + (40 if dy else 0)], [w, h]
    for name, edge, delta in [("right edge", (1, 0), (-160, 0)), ("bottom edge", (0, 1), (0, -100)), ("bottom-right corner", (1, 1), (90, 70))]:
        at, was = grab_edge(*edge)
        seen = where(d, 120)
        send("down"); time.sleep(0.1)
        for _ in range(10):
            send(f"move {delta[0] / 10} {delta[1] / 10}"); time.sleep(0.03)
        send("up"); time.sleep(0.5)
        now = size(d)
        ok = abs(now[0] - (was[0] + delta[0])) <= 6 and abs(now[1] - (was[1] + delta[1])) <= 6
        note(ok, f"resize from the {name}: pressed 2 px inside it at {at}, moved {delta}, window went {was} -> {now}")
        send("move -60 -60"); time.sleep(0.15)
    # minimum size holds
    at, was = grab_edge(1, 0)
    send("down"); time.sleep(0.1)
    for _ in range(20):
        send("move -40 0"); time.sleep(0.02)
    send("up"); time.sleep(0.5)
    note(size(d)[0] == 900, f"resize stops at the 900 px minimum width: {was} -> {size(d)}")
    # the pointer is now far left of the released edge; bring it back over the window
    find(d)
    shot(d, "titlebar-min-width-900.png")
    note(js(d, "return document.querySelectorAll('.pp-headerbar .pp-winctl button').length === 3"), "below 1200 px the queue is closed, so the three window buttons sit at the end of the header bar")

    # --- the buttons, pressed with the real pointer -------------------------------------------
    find(d)
    move_to(d, *centre(d, ".pp-winctl [aria-label='Maximise']")); click(); time.sleep(0.6)
    note(maximized(d) is True, f"Maximise button: isMaximized={maximized(d)}, window {size(d)}")
    find(d); move_to(d, *centre(d, ".pp-winctl [aria-label='Restore']")); click(); time.sleep(0.6)
    note(maximized(d) is False, f"Restore button: isMaximized={maximized(d)}, window {size(d)}")
    find(d); move_to(d, *centre(d, ".pp-winctl [aria-label='Minimise']")); click(); time.sleep(0.6)
    minimized = d.execute_async_script("const done = arguments[0]; window.__TAURI_INTERNALS__.invoke('plugin:window|is_minimized', { label: 'main' }).then(done, (e) => done('error ' + e))")
    note(None, f"Minimise button pressed: the minimize call was accepted (no error surfaced); isMinimized reads {minimized}. Wayland does not tell a client it is minimised, so this one needs eyes on a real desktop.")
    d.execute_async_script("const done = arguments[0]; window.__TAURI_INTERNALS__.invoke('plugin:window|unminimize', { label: 'main' }).then(done, done)")
    time.sleep(0.4)

for layout, expected_side, expected in [("appmenu:close", "right", ["Close"]), ("close,minimize,maximize:appmenu", "left", ["Close", "Minimise", "Maximise"]), ("nonsense", "right", ["Close"])]:
    with app(layout=layout, size=(1280, 800)) as d:
        left = js(d, "return [...document.querySelectorAll('.pp-sidebar__head .pp-winctl button')].map((b) => b.getAttribute('aria-label'))")
        right = js(d, "return [...document.querySelectorAll('.pp-queue__head .pp-winctl button, .pp-headerbar .pp-winctl button')].map((b) => b.getAttribute('aria-label'))")
        ok = (left if expected_side == "left" else right) == expected and (right if expected_side == "left" else left) == []
        note(ok, f"layout '{layout}': left of the sidebar head {left}, top-right corner {right}")
        shot(d, f"titlebar-layout-{expected_side}-{len(expected)}.png")
        if layout == "appmenu:close":
            js(d, TRACK)
            try:
                find(d); move_to(d, *centre(d, ".pp-winctl [aria-label='Close']")); click(); time.sleep(1.0)
                try:
                    d.title; closed = False
                except Exception:
                    closed = True
                note(closed, f"Close button, pressed with the pointer: the app exited ({closed})")
            except RuntimeError as error:
                note(False, f"Close button: {error}")

pointer.stdin.write("quit\n"); pointer.stdin.flush(); pointer.wait(timeout=5)
note(None, f"{failures} failures")
(PROOF / "titlebar.txt").write_text("\n".join(lines) + "\n")
sys.exit(1 if failures else 0)

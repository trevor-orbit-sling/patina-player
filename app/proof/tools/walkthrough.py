"""Release-build proof in the private headless compositor: launch, Next-press timing, keyboard focus
on every page, the states a kind sample library never shows, worst-case data, and window sizes.

Run:  PP_BINARY=target/release/patina-player app/proof/tools/headless.sh uv run --with selenium --with pillow python app/proof/tools/walkthrough.py
"""
import os, re, statistics, sys, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
from drive import BINARY, PROOF, app, give_keyboard_focus, goto, js, resize, settle, shot
from selenium.webdriver.common.action_chains import ActionChains
from selenium.webdriver.common.by import By
from selenium.webdriver.common.keys import Keys
assert os.environ.get("PP_HEADLESS") == "1", "run this through headless.sh"

lines, failures = [], 0
def note(ok, text):
    global failures
    if ok is not None: failures += not ok
    lines.append(f"{'INFO' if ok is None else 'PASS' if ok else 'FAIL'}  {text}"); print(lines[-1], flush=True)
def section(title):
    lines.append(f"\n{title}"); print(lines[-1], flush=True)
def chip(d, group, label):
    d.find_element(By.XPATH, f"//*[@role='radiogroup'][@aria-label='{group}']//button[normalize-space()='{label}']").click()
def keys(d, *k):
    ActionChains(d).send_keys(*k).perform(); time.sleep(0.05)
ERRORS = "window.__ppErrors = window.__ppErrors || []; if (!window.__ppHooked) { window.__ppHooked = 1; addEventListener('error', (e) => __ppErrors.push(String(e.message))); addEventListener('unhandledrejection', (e) => __ppErrors.push(String(e.reason))); }"
OVERFLOW = "return [document.documentElement.scrollWidth, innerWidth, [...document.querySelectorAll('.pp-headerbar, .pp-transport, .pp-queue__head, .pp-page-head')].filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.className.split(' ')[0])]"
PAGES = ["/", "/albums", "/artists", "/album-artists", "/genres", "/tracks", "/playlists", "/settings"]

section(f"1. Release build launches: {BINARY}")
with app(size=(1280, 800)) as d:
    focused = give_keyboard_focus(d)
    js(d, ERRORS)
    note(BINARY.name == "patina-player" and "release" in str(BINARY), f"window up, title '{d.title}', mode {js(d, 'return document.documentElement.dataset.ppMode')}, {js(d, 'return [innerWidth, innerHeight]')}")
    for mode in ["Light", "Dark", "Black"]:
        goto(d, "/settings"); chip(d, "Theme mode", mode); goto(d, "/"); settle(d)
        note(js(d, "return document.documentElement.dataset.ppMode") == mode.lower(), f"frame in {mode.lower()}: surface {js(d, 'return getComputedStyle(document.body).backgroundColor')}")
        shot(d, f"release-{mode.lower()}-home.png")

    section("2. Next re-themes within 150 ms (release build, command to tokens applied)")
    timing = PROOF / "scratch-timing.log"
    done = len(timing.read_text().splitlines())
    for _ in range(14):
        js(d, "document.querySelector('.pp-transport [aria-label=\"Next\"]').click()"); time.sleep(0.6)
    rows = [l for l in timing.read_text().splitlines()[done:] if "reason=cover" in l]
    def col(name): return [float(re.search(name + r"=([\d.]+)", l).group(1)) for l in rows]
    tokens, frame, engine = col("command_to_tokens_ms"), col("command_to_frame_ms"), col("engine_ms")
    lines.extend("      " + l for l in rows)
    note(len(rows) >= 12 and max(tokens) < 150 and max(frame) < 150,
         f"{len(rows)} Next presses: command to tokens median {statistics.median(tokens):.0f} ms, max {max(tokens):.0f} ms; to the next frame median {statistics.median(frame):.0f} ms, max {max(frame):.0f} ms; "
         f"colour engine median {statistics.median(engine):.1f} ms. Budget 150 ms.")

    section("3. Keyboard: every Tab stop on every page shows a focus ring")
    RING = """
      const e = document.activeElement; if (!e || e === document.body) return null;
      const ring = (n) => { const s = getComputedStyle(n); return s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) >= 2; };
      const name = (e.getAttribute('aria-label') || e.textContent || e.getAttribute('title') || e.tagName).trim().replace(/\\s+/g, ' ').slice(0, 32);
      const r = e.getBoundingClientRect();
      return { name, tag: e.tagName.toLowerCase(), ring: ring(e) || !!e.closest('.pp-field, .pp-jump__input') && ring(e.closest('.pp-field, .pp-jump__input')) || (e.id === 'pp-jump-input'), onscreen: r.width > 0 && r.bottom > 0 && r.top < innerHeight };
    """
    note(focused and js(d, "return document.hasFocus()"), f"the window has keyboard focus (document.hasFocus() = {js(d, 'return document.hasFocus()')}); WebKit only draws focus rings in a focused window")
    total = 0
    for path in PAGES:
        goto(d, path); js(d, "document.activeElement?.blur(); document.querySelector('.pp-main').scrollTop = 0")
        seen, bad, first = [], [], None
        for _ in range(140):
            keys(d, Keys.TAB)
            stop = js(d, RING)
            if stop is None: continue
            key = (stop["name"], stop["tag"])
            if key == first: break
            first = first or key
            seen.append(stop["name"])
            if not stop["ring"]: bad.append(stop["name"])
        total += len(seen)
        note(not bad and len(seen) > 10, f"{path}: {len(seen)} Tab stops, {len(bad)} without a visible ring{': ' + ', '.join(bad[:5]) if bad else ''}")
        if path == "/settings":
            shot(d, "keyboard-focus-settings.png")
    note(None, f"{total} Tab stops checked in all")

    goto(d, "/")
    keys(d, Keys.TAB, Keys.TAB); shot(d, "keyboard-focus-ring.png")
    ActionChains(d).key_down(Keys.CONTROL).send_keys("k").key_up(Keys.CONTROL).perform(); time.sleep(0.2)
    opened = js(d, "return [document.querySelector('dialog.pp-jump').open, document.activeElement.id, document.querySelector('.pp-shell').inert]")
    shot(d, "jump-open.png")
    keys(d, "abc"); typed = js(d, "return document.getElementById('pp-jump-input').value")
    keys(d, Keys.ESCAPE); time.sleep(0.2)
    closed = js(d, "return [document.querySelector('dialog.pp-jump').open, document.activeElement.getAttribute('aria-label') || document.activeElement.textContent.trim().slice(0, 20)]")
    note(opened == [True, "pp-jump-input", True] and typed == "abc" and closed[0] is False, f"Ctrl+K opens Jump with focus in its field (open, focus, page inert = {opened}), typing lands there ('{typed}'), Esc closes it and focus returns to '{closed[1]}'")
    was = js(d, "return document.querySelector('.pp-window').dataset.queue")
    ActionChains(d).key_down(Keys.CONTROL).send_keys("q").key_up(Keys.CONTROL).perform(); time.sleep(0.2)
    now = js(d, "return document.querySelector('.pp-window').dataset.queue")
    ActionChains(d).key_down(Keys.CONTROL).send_keys("q").key_up(Keys.CONTROL).perform(); time.sleep(0.2)
    note(was == "open" and now == "closed", f"Ctrl+Q toggles the queue panel ({was} -> {now} -> {js(d, 'return document.querySelector(\".pp-window\").dataset.queue')})")
    js(d, "document.activeElement?.blur()"); playing = js(d, "return document.querySelector('.pp-window').classList.contains('is-playing')")
    keys(d, Keys.SPACE); time.sleep(0.2)
    note(js(d, "return document.querySelector('.pp-window').classList.contains('is-playing')") != playing, "Space toggles play and pause when no field or control has focus")
    keys(d, Keys.SPACE)
    goto(d, "/tracks")
    js(d, "document.querySelector('.pp-table__body .pp-table__row').focus()")
    keys(d, Keys.ARROW_DOWN); ActionChains(d).key_down(Keys.SHIFT).send_keys(Keys.ARROW_DOWN, Keys.ARROW_DOWN).key_up(Keys.SHIFT).perform(); time.sleep(0.2)
    picked = js(d, "return [document.querySelectorAll('.pp-table__row[aria-selected=true]').length, document.querySelector('.pp-batch__count')?.textContent, document.activeElement.getAttribute('aria-rowindex')]")
    shot(d, "tracks-selection.png")
    keys(d, Keys.ENTER); time.sleep(0.3)
    note(picked[0] == 3 and picked[1] == "3 selected", f"track table: arrows move, Shift extends ({picked[0]} rows selected, bar says '{picked[1]}', focus on row {picked[2]}); Enter plays '{js(d, 'return document.querySelector(\".pp-now__title\").textContent')}'")

    section("4. Window sizes (no sideways scroll, nothing clipped)")
    for w, h in [(900, 600), (1000, 700), (1440, 900)]:
        resize(d, w, h)
        for path in PAGES:
            goto(d, path)
            sw, iw, clipped = js(d, OVERFLOW)
            if sw > iw or clipped:
                note(False, f"{w}x{h} {path}: page {sw}/{iw} px, overflowing bars {clipped}")
        for path, name in [("/", "home"), ("/albums", "albums"), ("/tracks", "tracks"), ("/settings", "settings")]:
            goto(d, path); settle(d, 200); shot(d, f"size-{w}x{h}-{name}.png")
        note(True, f"{w}x{h}: all {len(PAGES)} pages checked for sideways overflow")
    resize(d, 1000, 700); goto(d, "/")
    d.find_element(By.CSS_SELECTOR, "#pp-queue-toggle").click(); time.sleep(0.5)
    head = js(d, "const h = document.querySelector('.pp-queue__head'); return [h.scrollWidth <= h.clientWidth, [...h.querySelectorAll('button')].map((b) => b.getAttribute('aria-label')), document.activeElement.getAttribute('aria-label'), Math.round(h.getBoundingClientRect().right), innerWidth]")
    shot(d, "queue-slide-over-1000.png")
    keys(d, Keys.ESCAPE); time.sleep(0.4)
    back = js(d, "return [getComputedStyle(document.querySelector('.pp-queue')).visibility, document.activeElement.id]")
    note(head[0] and head[1][-1] == "Close" and head[2] == "Hide queue" and back == ["hidden", "pp-queue-toggle"],
         f"queue slide-over at 1000 px: head fits ({head[3]} of {head[4]} px) with {head[1]}, focus moved to '{head[2]}'; Esc hid it and focus went back to the Queue button ({back})")
    resize(d, 1280, 800)
    goto(d, "/settings"); chip(d, "Theme mode", "Dark"); settle(d); shot(d, "release-dark-settings.png")
    goto(d, "/albums"); settle(d); shot(d, "release-dark-albums.png")
    note(not js(d, "return window.__ppErrors"), f"no uncaught errors or rejected promises in the page during the whole run: {js(d, 'return window.__ppErrors')}")

section("5. States and worst-case data (mock scenarios, same boundary as the demo data)")
with app(size=(1280, 800)) as d:
    def scenario(name):
        js(d, "sessionStorage.setItem('pp-mock-scenario', arguments[0]); location.href = '/'", name)
        time.sleep(0.3 if name == "slow" else 1.2)
    scenario("empty")
    for path, expect in [("/", "Your library is empty"), ("/albums", "No albums yet"), ("/tracks", "No tracks yet"), ("/artists", "No artists yet"), ("/genres", "No genres yet"), ("/playlists", "No playlists yet")]:
        goto(d, path)
        note(js(d, "return document.querySelector('.pp-main .pp-empty__title')?.textContent") == expect, f"empty {path}: '{expect}'")
    note(js(d, "return [document.querySelector('.pp-transport .idle')?.textContent.trim(), document.querySelector('.pp-queue .pp-empty__title')?.textContent]") == ["Nothing is playing. Double-click an album or a track to start.", "The queue is empty"],
         "empty: the transport says nothing is playing and the queue says it is empty; colours fall back to the default seed: " + js(d, "return getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary').trim()"))
    goto(d, "/"); shot(d, "state-empty-home.png")
    scenario("error")
    for path in ["/", "/albums", "/tracks"]:
        goto(d, path)
        alert = js(d, "const a = document.querySelector('.pp-main [role=alert]'); return a && [a.querySelector('.pp-banner__text').textContent.trim(), a.querySelector('button').textContent.trim()]")
        note(bool(alert) and alert[1] == "Try again", f"error {path}: {alert}")
    shot(d, "state-error-tracks.png")
    scenario("slow")
    early = js(d, "return document.querySelectorAll('.pp-main .pp-skel').length"); time.sleep(0.45)
    late = js(d, "return document.querySelectorAll('.pp-main .pp-skel').length"); shot(d, "state-loading-home.png"); time.sleep(1.4)
    after = js(d, "return [document.querySelectorAll('.pp-main .pp-skel').length, document.querySelectorAll('.pp-main .pp-tile').length]")
    note(late > 0 and after[0] == 0 and after[1] > 0, f"slow: {early} skeleton blocks in the first 300 ms, {late} after it, then {after[1]} album tiles and {after[0]} skeletons once loaded")
    scenario("worst")
    for w, h in [(900, 600), (1440, 900)]:
        resize(d, w, h)
        for path in PAGES[:-1]:
            goto(d, path)
            sw, iw, clipped = js(d, OVERFLOW)
            leaked = js(d, "return /undefined|NaN|null|\\[object/.test(document.querySelector('.pp-main').innerText) || !!document.querySelector('.pp-main b, .pp-main script')")
            if sw > iw or clipped or leaked:
                note(False, f"worst case {w}x{h} {path}: page {sw}/{iw}, overflowing {clipped}, leaked markup or null text {leaked}")
        for path, name in [("/albums", "albums"), ("/tracks", "tracks"), ("/artists", "artists")]:
            goto(d, path); settle(d, 200); shot(d, f"worst-{w}x{h}-{name}.png")
        note(True, f"worst case at {w}x{h}: 7 pages checked for overflow, leaked markup and null text")
    goto(d, "/tracks")
    js(d, "document.querySelectorAll('.pp-table__body .pp-table__row')[1].dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))"); time.sleep(0.5)
    sw, iw, clipped = js(d, OVERFLOW)
    shot(d, "worst-1440x900-playing-long-title.png")
    note(sw <= iw and not clipped, f"playing a worst-case track ('{js(d, 'return document.querySelector(\".pp-now__title\").textContent.slice(0, 40)')}…'): transport and queue hold ({sw}/{iw} px, overflowing {clipped})")

note(None, f"{failures} failures")
(PROOF / "walkthrough.txt").write_text("\n".join(lines) + "\n")
sys.exit(1 if failures else 0)

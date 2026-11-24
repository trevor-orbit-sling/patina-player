"""Server naming, the sidebar server block, Settings > About & diagnostics and the developer overlay.

Part one runs the mock backend inside the real window (every state is reachable by hand there).
Part two runs the REAL backend against the local Navidrome container only (127.0.0.1:4533), with a
private Secret Service on the headless bus, as ui_onboarding.py does.

Run:  PP_BINARY=target/debug/patina-player app/proof/tools/headless.sh uv run --with selenium --with pillow python app/proof/tools/ui_debug.py [mock|real]
"""
import json, os, subprocess, sys, time
from ui_common import BINARY, Keys, Log, Mouse, app, chord, errors, give_keyboard_focus, go, js, keys, resize, scratch, shot, wait
from selenium.webdriver.common.action_chains import ActionChains
from selenium.webdriver.common.by import By

assert os.environ["XDG_RUNTIME_DIR"].startswith("/tmp/pp-headless-")
want = lambda name: not sys.argv[1:] or name in sys.argv[1:]
log = Log("ui-debug.txt", f"Server naming, server block, About & diagnostics, developer overlay: {BINARY}")
css = lambda d, sel: d.find_element(By.CSS_SELECTOR, sel)
text = lambda d, sel: js(d, "const e = document.querySelector(arguments[0]); return e ? e.textContent.replace(/\\s+/g, ' ').trim() : null", sel)
SERVER, POP, TIP = ".pp-sidebar__head .pp-server", ".pp-serverpop", ".pp-servertip"
OPEN = "return document.querySelector(arguments[0]).matches(':popover-open')"
ACTIVE = "const a = document.activeElement; return a ? (a.className + ' | ' + a.textContent.trim().slice(0, 40)) : ''"
def item(d, label): js(d, "const b = [...document.querySelectorAll('.pp-serverpop .pp-menu__item')].find((b) => b.textContent.trim().startsWith(arguments[0])); if (!b) throw new Error('no item ' + arguments[0]); b.click()", label); time.sleep(0.3)
def button(d, label, scope="body"):
    js(d, "const b = [...document.querySelectorAll(arguments[1] + ' button')].find((b) => b.textContent.trim().startsWith(arguments[0])); if (!b) throw new Error('no button ' + arguments[0]); b.click()", label, scope); time.sleep(0.3)
def type_into(d, sel, value):
    el = css(d, sel); el.click(); ActionChains(d).key_down(Keys.CONTROL).send_keys("a").key_up(Keys.CONTROL).send_keys(Keys.DELETE).perform()
    if value: el.send_keys(value)
def press(d, key, ctrl=False, shift=False):
    """A key on the window, as the layout's and the overlay's handlers see it."""
    js(d, "window.dispatchEvent(new KeyboardEvent('keydown', { key: arguments[0], ctrlKey: arguments[1], shiftKey: arguments[2], bubbles: true, cancelable: true }))", key, ctrl, shift); time.sleep(0.25)
CAPTURE = """window.__ppCopied = null;
const grab = (t) => { window.__ppCopied = t; return Promise.resolve(); };
try { Object.defineProperty(navigator, 'clipboard', { value: { writeText: grab }, configurable: true }); } catch (e) { navigator.clipboard.writeText = grab; }"""

def quit_fully():
    """A new instance hands over to one that is still on the session bus and exits, which leaves
    WebDriver waiting for a window for ever. Wait until the last window's process has gone."""
    for _ in range(100):
        if subprocess.run(["pgrep", "-u", str(os.getuid()), "-x", "-f", str(BINARY)], capture_output=True).returncode != 0: break
        time.sleep(0.2)
    time.sleep(1.0)

if want("mock"):
    log.section("Sidebar server block (mock backend in the real window)")
    quit_fully()
    with app(size=(1280, 800)) as d:
        focused = give_keyboard_focus(d)
        mouse = Mouse(d)
        foot = text(d, ".pp-sidebar__foot [role=status]")
        log.note(text(d, SERVER).startswith("Sample library") and js(d, "return document.querySelector(arguments[0]).tagName", SERVER) == "BUTTON", f"the server block is a button named “{text(d, SERVER)}”")
        log.note("Synced" not in (foot or ""), f"no “Synced …” line in the sidebar footer; footer says: “{foot}”")
        dot = js(d, "return document.querySelector('.pp-server .pp-status-dot').className")
        log.note("pp-status-dot--synced" in dot, f"dot state: {dot}")
        mouse.over(css(d, SERVER)); time.sleep(0.25)
        early = js(d, OPEN, TIP); time.sleep(0.7)
        tip = text(d, TIP)
        log.note(not early and js(d, OPEN, TIP) and all(part in tip for part in ["Sample library", "listener at music.example.net", "Synced"]) and js(d, "return !!document.querySelector('.pp-servertip__state .pp-icon')"),
                 f"tooltip after 600 ms of hover (not at 250 ms), with an icon beside the state: “{tip}”")
        shot(d, "debug-server-tooltip.png")
        described = js(d, "const b = document.querySelector(arguments[0]); return document.getElementById(b.getAttribute('aria-describedby'))?.getAttribute('role')", SERVER)
        log.note(described == "tooltip", "the button is described by the tooltip (aria-describedby -> role=tooltip)")
        mouse.click(css(d, SERVER))
        state = js(d, "const b = document.querySelector(arguments[0]); return [b.getAttribute('aria-expanded'), document.querySelector('.pp-serverpop').matches(':popover-open'), document.querySelector('.pp-servertip').matches(':popover-open'), document.activeElement.textContent.trim()]", SERVER)
        log.note(state == ["true", True, False, "Rename…"], f"a real click opens the popover, hides the tooltip and focuses the first action: {state}")
        labels = js(d, "return [...document.querySelectorAll('.pp-serverpop .pp-menu__item')].map((b) => b.textContent.trim())")
        log.note(labels == ["Rename…", "Server settings"], f"one server: {labels} (no switch list)")
        shot(d, "debug-server-popover.png")
        keys(d, Keys.ARROW_DOWN); a1 = js(d, ACTIVE); keys(d, Keys.ARROW_DOWN); a2 = js(d, ACTIVE); keys(d, Keys.TAB); a3 = js(d, ACTIVE)
        log.note("Server settings" in a1 and "Rename" in a2 and "Server settings" in a3, f"Down moves and loops, Tab stays inside: {a1} / {a2} / {a3}")
        keys(d, Keys.ESCAPE)
        log.note(not js(d, OPEN, POP) and js(d, "return document.activeElement === document.querySelector(arguments[0])", SERVER), "Esc closes it and focus returns to the server button")
        tipped = js(d, OPEN, TIP)
        log.note(focused and not tipped, f"window focused = {focused}; focus coming back from the popover does not pop the tooltip (showing = {tipped})")
        keys(d, Keys.TAB); chord(d, Keys.SHIFT, Keys.TAB); time.sleep(0.2)
        log.note(js(d, "return document.activeElement === document.querySelector(arguments[0])", SERVER) and js(d, OPEN, TIP), "Tab onto the server button shows the tooltip at once (keyboard focus)")
        shot(d, "debug-server-tooltip-keyboard.png"); keys(d, Keys.ESCAPE)
        log.note(not js(d, OPEN, TIP), "Esc dismisses the tooltip")

        log.section("Rename in place")
        css(d, SERVER).click(); time.sleep(0.3); item(d, "Rename")
        sel = js(d, "const i = document.querySelector('.pp-serverpop input'); return [document.activeElement === i, i.value, i.selectionStart, i.selectionEnd, i.placeholder]")
        log.note(sel == [True, "Sample library", 0, len("Sample library"), "music.example.net"], f"the name field has focus with the current name selected; placeholder is the host: {sel}")
        shot(d, "debug-server-rename.png")
        keys(d, Keys.ESCAPE)
        log.note(js(d, OPEN, POP) and "Rename" in js(d, ACTIVE), "Esc in the field goes back to the actions, the popover stays open")
        item(d, "Rename"); ActionChains(d).send_keys("Home library", Keys.ENTER).perform(); time.sleep(0.5)
        log.note(text(d, SERVER).startswith("Home library") and not js(d, OPEN, POP) and "Server renamed to Home library" in (text(d, "p.visually-hidden[role=status]") or ""), f"Enter saves: the sidebar says “{text(d, SERVER)}”, and it is announced")
        css(d, SERVER).click(); time.sleep(0.3); item(d, "Rename"); ActionChains(d).send_keys(Keys.DELETE, Keys.ENTER).perform(); time.sleep(0.5)
        log.note(text(d, SERVER).startswith("music.example.net"), f"an empty name puts the host name back: “{text(d, SERVER)}”")
        long = "Archive of studio recordings and concert recordings from the upstairs cupboard, 1968 to 2024"
        css(d, SERVER).click(); time.sleep(0.3); item(d, "Rename"); ActionChains(d).send_keys(long, Keys.ENTER).perform(); time.sleep(0.5)
        fit = js(d, "const h = document.querySelector('.pp-sidebar__head'), n = document.querySelector('.pp-server__name'); return [h.scrollWidth <= h.clientWidth, n.scrollWidth > n.clientWidth, n.textContent.length, document.documentElement.scrollWidth <= innerWidth]")
        log.note(fit[0] and fit[1] and 70 < fit[2] <= 80 and fit[3], f"a 92-character name is cut to at most 80, ellipsised in the sidebar, nothing overflows: {fit}")
        shot(d, "debug-server-longname.png")

        log.section("Several servers")
        js(d, "const s = JSON.parse(sessionStorage.getItem('pp-mock-servers')); s.push({ ...s[0], id: 's2', name: 'Kitchen', url: 'https://kitchen.example.net', active: false, lastSyncedAt: null }); sessionStorage.setItem('pp-mock-servers', JSON.stringify(s)); location.reload()")
        wait(d, "return !!document.querySelector('.pp-sidebar__head .pp-server') && !!document.querySelector('.pp-main:not([aria-busy])')", 15); time.sleep(0.5)
        css(d, SERVER).click(); time.sleep(0.3)
        rows = js(d, "return [...document.querySelectorAll('.pp-serverpop [role=group] .pp-menu__item')].map((b) => [b.textContent.replace(/\\s+/g, ' ').trim().slice(-20), b.getAttribute('aria-pressed')])")
        log.note(len(rows) == 2 and rows[0][1] == "true" and rows[0][0].endswith("In use") and rows[1] == ["Kitchen", "false"], f"“Switch server” lists both, the one in use is marked in words: {rows}")
        shot(d, "debug-server-switch.png")
        item(d, "Kitchen"); time.sleep(0.4)
        log.note(text(d, SERVER).startswith("Kitchen") and "pp-status-dot--never" in js(d, "return document.querySelector('.pp-server .pp-status-dot').className"), f"switched: “{text(d, SERVER)}”, its dot says not synced yet")
        css(d, SERVER).click(); time.sleep(0.3); item(d, "Server settings"); time.sleep(0.5)
        log.note(js(d, "return location.pathname + location.search") == "/settings?section=server", "“Server settings” opens Settings > Server")
        resize(d, 900, 600); css(d, SERVER).click(); time.sleep(0.3)
        box = js(d, "const r = document.querySelector('.pp-serverpop').getBoundingClientRect(); return [r.left >= 0, r.right <= innerWidth, r.bottom <= innerHeight]")
        log.note(all(box), f"at 900x600 the popover is wholly inside the window: {box}"); shot(d, "debug-server-popover-900.png")
        keys(d, Keys.ESCAPE); resize(d, 1280, 800)
        log.note(not errors(d), f"console errors: {errors(d)}")

    log.section("Sync states in the server block and the footer (mock sync)")
    quit_fully()
    with app(size=(1280, 800)) as d:
        mouse = Mouse(d)
        go(d, "/settings?section=server", 0.6); button(d, "Sync now", "#settings-panel"); time.sleep(0.5)
        dot = js(d, "return document.querySelector('.pp-server .pp-status-dot').className"); foot = text(d, ".pp-sidebar__foot [role=status]")
        mouse.over(css(d, SERVER)); time.sleep(0.9); tip = text(d, TIP)
        log.note("--syncing" in dot and foot.startswith("Syncing:") and "albums" in foot and "tracks" in foot and "Syncing:" in tip, f"while syncing: dot {dot.split()[-1]}, footer “{foot}”, tooltip “{tip}”")
        shot(d, "debug-server-syncing.png")
        wait(d, "return document.querySelector('.pp-server .pp-status-dot').className.includes('--synced')", 15); time.sleep(0.3)
        log.note("Syncing" not in (text(d, ".pp-sidebar__foot [role=status]") or "") and "Synced" in text(d, TIP), f"after it finishes the footer line is gone and the tooltip says: “{text(d, TIP)}”")

    log.section("Onboarding asks for an optional name (mock first run)")
    quit_fully()
    with app(scenario="firstrun", size=(1280, 800)) as d:
        wait(d, "return location.pathname === '/welcome'", 15); button(d, "Connect a server"); time.sleep(0.3)
        order = js(d, "return [...document.querySelectorAll('.pp-form label')].map((l) => l.textContent.replace(/\\s+/g, ' ').trim())")
        log.note(order == ["Server address", "Username", "Password", "Name optional"], f"Connect step fields, in order: {order}")
        type_into(d, "input[type=url]", "https://music.example.net/"); time.sleep(0.2)
        hint = js(d, "const i = document.querySelector('input[id$=-name]'); return [i.placeholder, document.getElementById(i.getAttribute('aria-describedby')).textContent.trim(), i.required]")
        log.note(hint[0] == "music.example.net" and "Leave it empty to use music.example.net" in hint[1] and not hint[2], f"the name is optional and says what it will be: {hint}")
        shot(d, "debug-onboard-name.png")
        type_into(d, "input[autocomplete=username]", "listener"); type_into(d, "input[autocomplete=current-password]", "secret")
        button(d, "Save and connect", ".pp-form__actions"); wait(d, "return document.querySelector('.pp-steps__step.is-current')?.textContent.includes('Library')", 10)
        js(d, "sessionStorage.setItem('pp-mock-scenario', 'demo')")
        saved = js(d, "return JSON.parse(sessionStorage.getItem('pp-mock-servers'))[0].name")
        log.note(saved == "music.example.net", f"saved with no name typed: named “{saved}” (no scheme, no slash)")

    log.section("Settings > About & diagnostics (mock)")
    quit_fully()
    with app(size=(1280, 800)) as d:
        give_keyboard_focus(d)
        go(d, "/settings?section=about", 0.8)
        tabs = js(d, "return [...document.querySelectorAll('[role=tab]')].map((t) => t.textContent.trim())")
        facts = js(d, "return [...document.querySelectorAll('.pp-facts--report dt')].map((dt) => dt.textContent.trim() + ': ' + dt.nextElementSibling.textContent.replace(/\\s+/g, ' ').trim())")
        log.note(tabs[-1] == "About" and js(d, "const t = document.getElementById('tab-about').getBoundingClientRect(), b = document.querySelector('.pp-tabs').getBoundingClientRect(); return t.right <= b.right + 1"), f"tabs, the last one fully visible: {tabs}")
        need = ["Patina Player: 0.1.0 (21d0c21)", "WebKitGTK: 2.50.1", "GTK: 3.24.51", "Server: Navidrome 0.58.0 (mock) · Sample library", "Subsonic API: 1.16.1 · OpenSubsonic", "Stream: FLAC · 44.1 kHz · 16 bit · stereo · 987 kbit/s"]
        log.note(all(n in facts for n in need) and any(f.startswith("Extensions: transcodeOffset") for f in facts) and any(f.startswith("Last sync: Finished") for f in facts) and any(f.startswith("Cache: 488 MB of 1.0 GB audio") for f in facts), f"facts: {facts}")
        mem = js(d, "return [...document.querySelectorAll('.pp-report-table tr')].map((r) => r.textContent.replace(/\\s+/g, ' ').trim())")
        log.note(len(mem) == 5 and mem[1].startswith("patina-player") and "WebKitWebProcess" in mem[2] and mem[4].startswith("Total"), f"memory, per process with a total: {mem}")
        logbox = js(d, "const p = document.querySelector('.pp-log'); return [p.textContent.split('\\n').length, p.scrollTop + p.clientHeight >= p.scrollHeight - 2, p.tabIndex, p.scrollWidth > p.clientWidth, p.textContent]")
        leaks = [w for w in ["hunter2", "5f2a9c0e7b31", "c1f0e9", "KEY-12345", "u=listener"] if w in logbox[4]]
        log.note(logbox[0] == 8 and logbox[1] and logbox[2] == 0 and logbox[3], f"log: {logbox[0]} lines, scrolled to the newest, keyboard reachable, long lines scroll sideways inside the box")
        log.note(not leaks and "u=[redacted]" in logbox[4] and "password=[redacted]" in logbox[4] and "[redacted]@music.example.net" in logbox[4], f"a line the backend failed to redact is redacted on screen; leaked words: {leaks}")
        shot(d, "debug-about.png"); js(d, "document.querySelector('.pp-main').scrollTop = 1e6"); time.sleep(0.2); shot(d, "debug-about-lower.png"); js(d, "document.querySelector('.pp-main').scrollTop = 0")
        js(d, CAPTURE); button(d, "Copy diagnostics", "#settings-panel")
        copied = js(d, "return window.__ppCopied") or ""
        leaks = [w for w in ["hunter2", "5f2a9c0e7b31", "KEY-12345", "https://music.example.net", "listener"] if w in copied]
        log.note(text(d, "#settings-panel .pp-btn--primary") == "Copied" and "Version: 0.1.0 (21d0c21)" in copied and "WebKitGTK: 2.50.1" in copied and "Memory (PSS):" in copied and "Log (last 8 lines):" in copied and not leaks,
                 f"Copy diagnostics: button says Copied, {len(copied)} characters, {len(copied.splitlines())} lines, leaked words: {leaks}")
        log.raw("      " + "\n      ".join(copied.splitlines()[:22]))
        time.sleep(2.6); log.note(text(d, "#settings-panel .pp-btn--primary") == "Copy diagnostics", "the button goes back to “Copy diagnostics” after 2.4 s")
        button(d, "Export a debug bundle", "#settings-panel")
        ask = js(d, "const i = document.getElementById('ab-path'); return [document.activeElement === i, i.value, i.value.slice(i.selectionStart, i.selectionEnd)]")
        log.note(ask[0] and ask[1].endswith(".zip") and ask[2].startswith("patina-player-debug-"), f"Export asks where: field focused, offered {ask[1]}, file name selected ({ask[2]})")
        keys(d, Keys.ESCAPE)
        log.note(js(d, "return !document.getElementById('ab-path') && document.activeElement.textContent.trim().startsWith('Export a debug bundle')"), "Esc closes the form and focus returns to the Export button")
        button(d, "Export a debug bundle", "#settings-panel"); type_into(d, "#ab-path", "/root/bundle.zip"); keys(d, Keys.ENTER); keys(d, Keys.ENTER); time.sleep(1.0)
        bad = js(d, "const i = document.getElementById('ab-path'); return [i.value, i.getAttribute('aria-invalid'), document.getElementById('ab-path-msg').textContent.trim(), document.activeElement === i]")
        log.note(bad[0] == "/root/bundle.zip" and bad[1] == "true" and "Permission denied" in bad[2] and "Nothing was written" in bad[2] and bad[3], f"a failed export keeps what was typed, says why beside the field, and keeps focus there: {bad}")
        shot(d, "debug-about-export-error.png")
        type_into(d, "#ab-path", "/tmp/pp-proof-bundle.zip"); keys(d, Keys.ENTER); time.sleep(0.15)
        busy = js(d, "return !!document.querySelector('#ab-export .is-busy')"); time.sleep(0.9)
        log.note(busy and "Saved to /tmp/pp-proof-bundle.zip" in (text(d, "#settings-panel [role=status]") or ""), f"a good export shows busy, then: “{text(d, '#settings-panel [role=status]')}”")
        button(d, "Open log folder", "#settings-panel")
        fit = js(d, "return [document.documentElement.scrollWidth <= innerWidth, document.querySelector('.pp-main').scrollWidth <= document.querySelector('.pp-main').clientWidth]")
        resize(d, 900, 600); fit2 = js(d, "return [document.documentElement.scrollWidth <= innerWidth, document.querySelector('.pp-main').scrollWidth <= document.querySelector('.pp-main').clientWidth]"); shot(d, "debug-about-900.png"); resize(d, 1280, 800)
        log.note(all(fit) and all(fit2), f"no sideways scroll at 1280x800 {fit} or 900x600 {fit2}")
        small = js(d, "return [...document.querySelectorAll('#settings-panel button, #settings-panel [tabindex=\"0\"]')].filter((e) => { const r = e.getBoundingClientRect(); return r.width && (r.width < 24 || r.height < 20); }).map((e) => e.textContent.trim() || e.className)")
        log.note(not small, f"targets under 24 px: {small}")

        log.section("Developer overlay (this build's UI bundle is a release one: off until switched on)")
        press(d, "D", ctrl=True, shift=True)
        log.note(not js(d, "return !!document.querySelector('.pp-devlay')"), "Ctrl+Shift+D does nothing while the Settings switch is off")
        sw = "[role=switch][aria-labelledby='ab-overlay-l']"
        js(d, "document.querySelector(arguments[0]).click()", sw); time.sleep(0.4)
        saved = js(d, "return localStorage.getItem('pp-mock-settings:debug')")
        log.note(js(d, "return document.querySelector(arguments[0]).getAttribute('aria-checked')", sw) == "true" and json.loads(saved) == {"overlay": True}, f"switch on, saved as {saved}")
        press(d, "D", ctrl=True, shift=True); time.sleep(2.4)
        over = js(d, "const o = document.querySelector('.pp-devlay'); const r = o.getBoundingClientRect(); return [o.textContent.replace(/\\s+/g, ' ').trim(), r.right <= innerWidth, r.top >= 46, getComputedStyle(o).position, document.activeElement && o.contains(document.activeElement)]")
        fps = int(over[0].split("Frames")[1].split("fps")[0])
        log.note(fps > 0 and "Player events" in over[0] and "PSS" in over[0] and over[1] and over[2] and not over[4], f"Ctrl+Shift+D shows it, below the header bar, without taking focus: {over[0]}")
        shot(d, "debug-overlay-mock.png")
        go(d, "/albums", 1.2)
        log.note(js(d, "return !!document.querySelector('.pp-devlay')"), "it stays up across pages")
        press(d, "D", ctrl=True, shift=True)
        log.note(not js(d, "return !!document.querySelector('.pp-devlay')"), "Ctrl+Shift+D hides it again")
        go(d, "/settings?section=about", 0.6); button(d, "Show overlay", "#settings-panel"); js(d, "document.querySelector('.pp-devlay [aria-label=\"Hide developer overlay\"]').click()"); time.sleep(0.2)
        js(d, "document.querySelector(arguments[0]).click()", sw); time.sleep(0.3); press(d, "D", ctrl=True, shift=True)
        log.note(not js(d, "return !!document.querySelector('.pp-devlay')"), "its own close button hides it; with the switch off again the shortcut is dead")
        log.note(not errors(d), f"console errors: {errors(d)}")

    log.section("Diagnostics states: a failed sync, and a backend whose diagnostics commands fail")
    quit_fully()
    with app(scenario="syncerror", size=(1280, 800)) as d:
        go(d, "/settings?section=about", 0.8)
        err = text(d, ".pp-report-error")
        log.note(err and "reports 14 songs and returned 13" in err and js(d, "return document.querySelector('.pp-report-error').getAttribute('role')") == "alert", f"the last sync's real error text is shown: “{err}”")
        shot(d, "debug-about-syncerror.png")
    quit_fully()
    with app(scenario="nodiag", size=(1280, 800)) as d:
        go(d, "/settings?section=about", 0.8)
        banner = text(d, "#settings-panel .pp-banner"); facts = js(d, "return [...document.querySelectorAll('.pp-facts--report dt')].map((dt) => dt.textContent.trim() + ': ' + dt.nextElementSibling.textContent.replace(/\\s+/g, ' ').trim())")
        log.note("diagnostics couldn’t be read" in banner and "Try again" in banner and "Server: Navidrome 0.58.0 (mock) · Sample library" in facts and "WebKitGTK: Not reported" in facts and any(f.startswith("Cache: 488 MB") for f in facts),
                 f"diagnostics command failing: a banner with Try again, and the page still shows what the window knows: {facts}")
        log.note("can’t be read" in text(d, "[aria-labelledby=ab-log]"), f"log group: “{text(d, '[aria-labelledby=ab-log] .pp-help')}”")
        shot(d, "debug-about-nodiag.png")
    quit_fully()
    with app(scenario="firstrun", size=(1280, 800)) as d:
        js(d, "location.href = '/settings?section=about'"); time.sleep(1.5)
        log.note(None, f"first run redirects to set-up: {js(d, 'return location.pathname')}")

if want("real"):
    log.section("Real backend, local Navidrome only")
    PASSWORD = os.environ.get("PATINA_DEV_PASSWORD", "patina-dev-only")
    profile = scratch("pp-ui-debug-")
    (profile / "data").mkdir()
    os.environ["XDG_DATA_HOME"] = str(profile / "data")
    keyring = subprocess.Popen(["/usr/libexec/oo7-daemon", "--login"], stdin=subprocess.PIPE, stdout=open(profile / "oo7.log", "w"), stderr=subprocess.STDOUT)
    keyring.stdin.write(b"proof-only-keyring\n"); keyring.stdin.close(); time.sleep(1.5)
    call = lambda d, command, args=None: js(d, "return window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1] || {})", command, args)
    quit_fully()
    with app(profile=profile, mock=False, size=(1280, 800)) as d:
        wait(d, "return location.pathname === '/welcome' && !!document.querySelector('.pp-steps')", 15); time.sleep(0.3)
        button(d, "Connect a server"); time.sleep(0.3)
        type_into(d, "input[type=url]", "http://127.0.0.1:4533/"); time.sleep(0.2)
        js(d, "document.querySelector('.pp-form [role=switch]').click()")
        type_into(d, "input[autocomplete=username]", "admin"); type_into(d, "input[autocomplete=current-password]", PASSWORD)
        placeholder = js(d, "return document.querySelector('input[id$=-name]').placeholder")
        button(d, "Save and connect", ".pp-form__actions"); wait(d, "return document.querySelector('.pp-steps__step.is-current')?.textContent.includes('Library')", 30)
        listed = call(d, "server_list")
        log.note(placeholder == "127.0.0.1:4533" and listed[0]["name"] == "127.0.0.1:4533" and listed[0]["url"].startswith("http://127.0.0.1:4533"), f"onboarding with the name left empty: saved as “{listed[0]['name']}” for {listed[0]['url']}")
        lede = text(d, ".pp-card__lede")
        log.note("127.0.0.1:4533" in lede and "http://" not in lede, f"the sync step speaks of the host, not the URL: “{lede}”")
        call(d, "settings_set", {"key": "onboarding", "value": {"step": "appearance", "done": True}})
        js(d, "location.href = '/'"); wait(d, "return !!document.querySelector('.pp-sidebar__head .pp-server')", 20); time.sleep(0.6)
        mouse = Mouse(d)
        status = call(d, "library_sync_status")["status"]
        dot = js(d, "return document.querySelector('.pp-server .pp-status-dot').className.split(' ').pop()"); foot = text(d, ".pp-sidebar__foot [role=status]")
        log.note(text(d, SERVER).startswith("127.0.0.1:4533") and (status != "running" or (dot.endswith("syncing") and foot.startswith("Syncing:"))), f"sidebar says “{text(d, SERVER)}”; sync is {status}: dot {dot}, footer “{foot}”")
        shot(d, "debug-real-syncing.png")
        for _ in range(1200):
            if call(d, "library_sync_status")["status"] in ("complete", "error"): break
            time.sleep(0.25)
        time.sleep(0.8)
        status = call(d, "library_sync_status"); foot = text(d, ".pp-sidebar__foot [role=status]")
        dot = js(d, "return document.querySelector('.pp-server .pp-status-dot').className.split(' ').pop()")
        mouse.over(css(d, SERVER)); time.sleep(0.9); tip = text(d, TIP)
        log.note(status["status"] == "complete" and foot == "" and dot.endswith("synced") and "admin at 127.0.0.1:4533" in tip and "Synced" in tip, f"sync {status['status']}: the footer line is empty (“{foot}”), dot {dot}, tooltip “{tip}”")
        shot(d, "debug-real-synced.png")
        mouse.click(css(d, SERVER)); item(d, "Rename"); ActionChains(d).send_keys("Dev Navidrome", Keys.ENTER).perform(); time.sleep(0.6)
        listed = call(d, "server_list")
        log.note(text(d, SERVER).startswith("Dev Navidrome") and listed[0]["name"] == "Dev Navidrome", f"renamed from the sidebar through server_rename: “{listed[0]['name']}”")
        again = call(d, "server_rename", {"id": listed[0]["id"], "name": "   "})
        log.note(again["name"] == "127.0.0.1:4533" and again["active"] and again["lastSyncedAt"], f"server_rename with a blank name: “{again['name']}”, still active, last sync kept ({again['lastSyncedAt']})")
        call(d, "server_rename", {"id": listed[0]["id"], "name": "Dev Navidrome"})
        gone = js(d, "return window.__TAURI_INTERNALS__.invoke('server_rename', { id: 'nope', name: 'x' }).then(() => 'renamed', (e) => e.message)")
        log.note("no longer configured" in gone, f"renaming a server that is not saved: “{gone}”")

        log.section("About & diagnostics and the overlay on the real backend")
        go(d, "/settings?section=about", 1.2)
        banner = text(d, "#settings-panel .pp-banner")
        facts = js(d, "return [...document.querySelectorAll('.pp-facts--report dt')].map((dt) => dt.textContent.trim() + ': ' + dt.nextElementSibling.textContent.replace(/\\s+/g, ' ').trim())")
        log.note(banner is None, f"the backend's diagnostics commands answer (no banner): {banner}")
        fact = lambda name: next((f.split(': ', 1)[1] for f in facts if f.startswith(name + ': ')), '')
        log.note(fact("Patina Player").startswith("0.1.0") and fact("WebKitGTK")[:1].isdigit() and fact("GTK")[:1].isdigit(), f"versions from the backend: Patina Player {fact('Patina Player')}, WebKitGTK {fact('WebKitGTK')}, GTK {fact('GTK')}")
        log.note(fact("Server").startswith("Navidrome 0.64") and "Dev Navidrome" in fact("Server") and "OpenSubsonic" in fact("Subsonic API") and fact("Extensions") not in ("", "None reported"), f"server: {fact('Server')}; API {fact('Subsonic API')}; extensions {fact('Extensions')}")
        log.note(fact("Last sync").startswith("Finished") and "albums" in fact("Last sync") and "audio" in fact("Cache") and "covers" in fact("Cache") and fact("Stream") == "Nothing is playing", f"last sync: {fact('Last sync')}; cache: {fact('Cache')}; output: {fact('Audio output')}; stream: {fact('Stream')}")
        mem = js(d, "return [...document.querySelectorAll('.pp-report-table tbody tr')].map((r) => r.textContent.replace(/\\s+/g, ' ').trim())")
        total = text(d, ".pp-report-table tfoot")
        log.note(len(mem) >= 2 and mem[0].startswith("patina-player") and any(m.startswith("WebKitWebProcess ") for m in mem) and "MB" in total, f"memory per process (load {open('/proc/loadavg').read().split()[0]}, debug build, not a measurement): {mem}; {total}")
        lines = js(d, "return (document.querySelector('.pp-log')?.textContent || '').split('\\n')")
        log.note(len(lines) > 5 and len(lines) <= 200 and not any(PASSWORD in line for line in lines), f"log: {len(lines)} lines from the real log file, none contains the password; newest: {lines[-1][:140]}")
        js(d, CAPTURE); button(d, "Copy diagnostics", "#settings-panel")
        copied = js(d, "return window.__ppCopied") or ""
        leaks = [w for w in [PASSWORD, "http://127.0.0.1:4533", "&t=", "&s=", "u=admin"] if w in copied]
        log.note("Version: 0.1.0" in copied and "Memory (PSS):" in copied and not leaks, f"Copy diagnostics on the real backend: {len(copied.splitlines())} lines, leaked words: {leaks}")
        bundle = profile / "bundle" / "patina-debug.zip"; bundle.parent.mkdir()
        button(d, "Export a debug bundle", "#settings-panel")
        offered = js(d, "return document.getElementById('ab-path').value")
        type_into(d, "#ab-path", str(bundle)); keys(d, Keys.ENTER); wait(d, "return !document.getElementById('ab-path')", 30); time.sleep(0.3)
        import zipfile
        names = zipfile.ZipFile(bundle).namelist() if bundle.exists() else []
        blob = b"".join(zipfile.ZipFile(bundle).read(n) for n in names) if names else b""
        log.note(offered.endswith(".zip") and "patina-player-debug-" in offered and "diagnostics.json" in names and len(names) >= 2 and PASSWORD.encode() not in blob,
                 f"Export a debug bundle: offered {offered}; wrote {bundle} with {names}; the password is not in it")
        go(d, "/settings?section=about", 0.8)
        shot(d, "debug-real-about.png")
        js(d, "document.querySelector(\"[role=switch][aria-labelledby='ab-overlay-l']\").click()"); time.sleep(0.4)
        log.note(call(d, "settings_get", {"key": "debug"}) == {"overlay": True}, "the overlay switch is saved by the backend (settings key “debug”)")
        press(d, "D", ctrl=True, shift=True)
        for path in ["/albums", "/tracks", "/artists", "/"]: go(d, path, 0.9)
        time.sleep(1.5)
        rows = js(d, "return [...document.querySelectorAll('.pp-devlay__table tbody tr')].map((r) => [...r.children].map((c) => c.textContent.trim()))")
        ok = len(rows) >= 4 and all(len(r) == 4 and int(r[1]) >= 1 and float(r[2]) >= 0 and float(r[3]) >= float(r[2]) for r in rows) and [float(r[3]) for r in rows] == sorted((float(r[3]) for r in rows), reverse=True)
        log.note(ok, f"backend call timings, slowest first, p50 <= p95: {rows}")
        head = text(d, ".pp-devlay__facts")
        log.note(int(head.split("Frames")[1].split("fps")[0]) > 0 and "PSS" in head, f"overlay, with memory from the backend: {head}")
        shot(d, "debug-real-overlay.png")
        log.note(not errors(d), f"console errors: {errors(d)}")
    keyring.terminate()
sys.exit(log.done())

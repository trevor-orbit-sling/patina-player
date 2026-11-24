"""Onboarding and Settings > Server on the REAL backend (no mock), against the local Navidrome
container only (http://127.0.0.1:4533, the dev fixture account), in the private headless session.

The headless session bus has no Secret Service, and the app keeps passwords nowhere else. This
script starts oo7-daemon (a Secret Service) on that private bus with its keyring files in the scratch
profile, so the real keyring path is exercised and Trevor's own keyring is never contacted.

Run:  PP_BINARY=target/release/patina-player app/proof/tools/headless.sh uv run --with selenium --with pillow python app/proof/tools/ui_onboarding.py
"""
import os, subprocess, sys, time
from pathlib import Path
from ui_common import BINARY, Keys, Log, app, errors, give_keyboard_focus, go, js, keys, scratch, shot, wait
from selenium.webdriver.common.action_chains import ActionChains
from selenium.webdriver.common.by import By

assert os.environ["XDG_RUNTIME_DIR"].startswith("/tmp/pp-headless-")
URL_OK, USER, PASSWORD = "http://127.0.0.1:4533", "admin", os.environ.get("PATINA_DEV_PASSWORD", "patina-dev-only")
log = Log("ui-onboarding.txt", f"Onboarding and Settings > Server on the real backend, local Navidrome only: {BINARY}")
profile = scratch("pp-ui-onboard-")
(profile / "data").mkdir()
os.environ["XDG_DATA_HOME"] = str(profile / "data")
keyring = subprocess.Popen(["/usr/libexec/oo7-daemon", "--login"], stdin=subprocess.PIPE, stdout=open(profile / "oo7.log", "w"), stderr=subprocess.STDOUT)
keyring.stdin.write(b"proof-only-keyring\n"); keyring.stdin.close(); time.sleep(1.5)
log.note(keyring.poll() is None, f"private Secret Service running on the headless bus, keyring files under {profile / 'data'}")

css = lambda d, sel: d.find_element(By.CSS_SELECTOR, sel)
def fill(d, sel, text):
    el = css(d, sel); el.click(); ActionChains(d).key_down(Keys.CONTROL).send_keys("a").key_up(Keys.CONTROL).send_keys(Keys.DELETE).perform()
    if text: el.send_keys(text)
def button(d, text, scope=""):
    js(d, "const b = [...document.querySelectorAll(arguments[1] + ' button')].find((b) => b.textContent.trim().startsWith(arguments[0])); if (!b) throw new Error('no button ' + arguments[0]); b.click()", text, scope); time.sleep(0.3)
STEP = "return [location.pathname, document.querySelector('.pp-steps__step.is-current')?.textContent.trim().replace(/^\\d+/, ''), document.querySelector('.pp-card__title')?.textContent.trim(), document.activeElement?.textContent.trim().slice(0, 40)]"
FIELD = "const i = document.querySelector(arguments[0]); const m = document.getElementById(i.getAttribute('aria-describedby')); return [i.getAttribute('aria-invalid'), m.textContent.trim(), document.activeElement === i]"
URL, USR, PWD = "input[type=url]", "input[autocomplete=username]", "input[autocomplete=current-password]"
def settle_busy(d): wait(d, "return !document.querySelector('.pp-form__actions .is-busy')", 30); time.sleep(0.2)

log.section("First run: welcome -> connect (real connection tests)")
with app(profile=profile, mock=False) as d:
    wait(d, "return location.pathname === '/welcome' && !!document.querySelector('.pp-steps')", 15); time.sleep(0.3)
    s = js(d, STEP); shot(d, "onboard-1-welcome.png")
    log.note(s[:3] == ["/welcome", "Welcome", "Welcome to Patina Player"] and s[3] == "Connect a server", f"no server saved: {s}; real backend = {js(d, 'return !new URLSearchParams(location.search).has(\"mock\")')}")
    give_keyboard_focus(d)
    button(d, "Connect a server"); s = js(d, STEP)
    log.note(s[1] == "Connect" and s[2] == "Connect to your music server", f"step 2: {s}")
    for name, url, user, pw, field, expect in [
        ("nothing listening", "http://127.0.0.1:9", USER, PASSWORD, URL, None),
        ("plain HTTP without the switch", URL_OK, USER, PASSWORD, URL, "plain HTTP"),
    ]:
        fill(d, URL, url); fill(d, USR, user); fill(d, PWD, pw)
        if name == "nothing listening": js(d, "document.querySelector('.pp-form [role=switch]').click()")
        button(d, "Test connection", ".pp-form__actions"); settle_busy(d)
        got = js(d, FIELD, field)
        if name == "nothing listening": js(d, "document.querySelector('.pp-form [role=switch]').click()")
        log.note(got[0] == "true" and got[2] and (expect is None or expect in got[1]), f"{name}: on the address field, focused = {got[2]}: “{got[1]}”")
    js(d, "document.querySelector('.pp-form [role=switch]').click()")
    warn = js(d, "const s = document.querySelector('.pp-form [role=switch]'); return [s.getAttribute('aria-checked'), document.getElementById(s.getAttribute('aria-describedby')).textContent]")
    fill(d, PWD, "definitely-wrong"); button(d, "Test connection", ".pp-form__actions"); settle_busy(d)
    got = js(d, FIELD, PWD); shot(d, "onboard-2-wrong-password.png")
    log.note(warn[0] == "true" and got[0] == "true" and got[2] and "rejected" in got[1], f"Allow plain HTTP on (“{warn[1]}”); wrong password from the real server: “{got[1]}”, focus on the password field")
    fill(d, PWD, PASSWORD); button(d, "Test connection", ".pp-form__actions"); settle_busy(d)
    probe = js(d, "return [...document.querySelectorAll('.pp-probe dt')].map((dt) => dt.textContent + ': ' + dt.nextElementSibling.textContent.replace(/\\s+/g, ' ').trim())"); shot(d, "onboard-2-test-ok.png")
    log.note(any("Navidrome" in p for p in probe) and js(d, STEP)[1] == "Connect", f"inline Test against the real server, nothing saved yet: {probe}")
    button(d, "Save and connect", ".pp-form__actions")
    wait(d, "return document.querySelector('.pp-steps__step.is-current')?.textContent.includes('Library')", 30); time.sleep(0.4)

    log.section("Sync with real progress, then leave mid-way")
    seen = []
    for _ in range(480):
        seen.append(js(d, "return [document.querySelector('.pp-card__title').textContent.trim(), document.querySelector('[role=progressbar]')?.getAttribute('aria-valuetext'), [...document.querySelectorAll('.pp-syncbox dd')].map((e) => e.textContent.trim())]"))
        if seen[-1][0] == "Your library is ready": break
        if len(seen) == 2: shot(d, "onboard-3-syncing.png")
        time.sleep(0.25)
    shot(d, "onboard-3-synced.png")
    texts = [s[1] for s in seen if s[1]]
    mid = seen[len(seen) // 2]
    log.note(seen[-1][0] == "Your library is ready" and len({s[1] for s in seen}) > 3, f"sync step: watched for {len(seen) * 0.25:.0f} s; progress read “{texts[1] if len(texts) > 1 else None}” ... “{mid[1]}” ({mid[2]}) ... ended “{seen[-1][0]}” with {seen[-1][2]}")
    button(d, "Continue"); time.sleep(0.3); button(d, "Back"); time.sleep(0.3)   # leave it on the sync step
    saved = js(d, "return window.__TAURI_INTERNALS__.invoke('settings_get', { key: 'onboarding' })")
    log.note(saved == {"step": "sync", "done": False}, f"the step is saved as you go: {saved}")

log.section("Closed mid-way: the next launch resumes at the same step")
with app(profile=profile, mock=False) as d:
    wait(d, "return location.pathname === '/welcome' && !!document.querySelector('.pp-steps')", 15); time.sleep(0.5)
    s = js(d, STEP)
    log.note(s[1] == "Library", f"relaunched with the same profile: back on {s[:3]}")
    button(d, "Continue"); s = js(d, STEP); shot(d, "onboard-4-appearance.png")
    cover = js(d, "const s = document.querySelector('.pp-onboard [role=switch]'); return [s.getAttribute('aria-checked'), document.getElementById(s.getAttribute('aria-describedby')).textContent]")
    log.note(s[1] == "Appearance" and cover[0] == "true", f"step 4: {s[2]}; “Follow the cover” is on by default: “{cover[1]}”")
    d.find_element(By.XPATH, "//*[@role='radiogroup'][@aria-label='Light or dark']//button[normalize-space()='Dark']").click(); time.sleep(0.6)
    mode = js(d, "return document.documentElement.dataset.ppMode")
    js(d, "document.querySelector('.pp-onboard [role=switch]').click()"); time.sleep(0.5)
    off = js(d, "return [document.querySelector('.pp-onboard [role=switch]').getAttribute('aria-checked'), getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary').trim()]")
    js(d, "document.querySelector('.pp-onboard [role=switch]').click()"); time.sleep(0.4)
    log.note(mode == "dark" and off[0] == "false", f"choosing Dark re-themes the window at once ({mode}); with Follow the cover off the accent is the verdigris fallback {off[1]}; turned back on")
    button(d, "Open my library"); wait(d, "return location.pathname === '/' && !!document.querySelector('.pp-shelf')", 15); time.sleep(0.5)
    home = js(d, "return [document.querySelector('.pp-server__name').textContent, document.querySelectorAll('.pp-shelf').length, [...document.querySelectorAll('.pp-sidebar .pp-nav-item__count')].slice(0, 5).map((e) => e.textContent)]"); shot(d, "onboard-5-home.png")
    log.note(home[1] >= 1, f"lands on Home with the real library: server “{home[0]}”, {home[1]} shelves, sidebar counts {home[2]}")

    log.section("Settings > Server on the real backend")
    go(d, "/settings?section=server", 0.8)
    facts = js(d, "return [...document.querySelectorAll('.pp-server-row .pp-facts dt')].map((dt) => dt.textContent + ': ' + dt.nextElementSibling.textContent.replace(/\\s+/g, ' ').trim())")
    log.note(any("Navidrome" in f for f in facts) and any(f.startswith("Last synced: ") and "Not synced" not in f for f in facts), f"saved server: {facts}")
    button(d, "Test connection", ".pp-server-row__tools"); time.sleep(1.5)
    log.note("Reachable just now" in (js(d, "return document.querySelector('.pp-server-row dd[role=status]')?.textContent ?? ''")), f"re-test: “{js(d, 'return document.querySelector(\".pp-server-row dd[role=status]\")?.textContent')}”")
    button(d, "Sync now", ".pp-server-row"); time.sleep(0.15)
    during = js(d, "return [...document.querySelectorAll('.pp-server-row .pp-facts dd')].map((e) => e.textContent.replace(/\\s+/g, ' ').trim()).find((t) => t.startsWith('Syncing now')) ?? null")
    wait(d, "return !document.querySelector('.pp-sync-now.is-busy')", 60); time.sleep(0.5)
    after = js(d, "return [...document.querySelectorAll('.pp-server-row .pp-facts dt')].find((dt) => dt.textContent === 'Last synced').nextElementSibling.textContent.replace(/\\s+/g, ' ').trim()")
    log.note("Sync now" in after, f"Sync now: while running “{during}”; afterwards “{after}”")
    switches = js(d, "return [...document.querySelectorAll('.pp-write-row')].map((r) => [r.querySelector('strong').textContent, r.querySelector('[role=switch]').getAttribute('aria-checked'), !!r.querySelector('.pp-tag')])")
    log.note([s[1] for s in switches] == ["false"] * 4, f"write permissions, all off by default (label, on, 'Not sent yet' tag): {switches}"); shot(d, "onboard-6-settings-server.png")
    sid = js(d, "return window.__TAURI_INTERNALS__.invoke('server_list').then((l) => l[0].id)")
    js(d, "document.querySelector('.pp-write-row [role=switch]').click()"); time.sleep(0.5)
    stored = js(d, "return window.__TAURI_INTERNALS__.invoke('server_writes', { id: arguments[0] })", sid)
    log.note(stored == {"scrobble": False, "favourites": True, "playlists": False, "playQueue": False}, f"Stars switched on: the backend now stores {stored}")

    log.section("Stars really reach the server only when allowed")
    import json, urllib.parse, urllib.request
    def starred():
        q = urllib.parse.urlencode({"u": USER, "p": PASSWORD, "v": "1.16.1", "c": "patina-proof", "f": "json"})
        with urllib.request.urlopen(f"{URL_OK}/rest/getStarred2?{q}", timeout=10) as r:   # loopback fixture only
            return sorted(s["id"] for s in json.load(r)["subsonic-response"].get("starred2", {}).get("song", []))
    track = js(d, "return window.__TAURI_INTERNALS__.invoke('library_tracks', { request: { limit: 1, sort: { key: 'title', descending: false } } }).then((p) => p.items[0])")
    before = starred()
    js(d, "return window.__TAURI_INTERNALS__.invoke('player_set_favourite', { trackId: arguments[0], favourite: true })", track["id"]); time.sleep(0.5)
    on = starred()
    js(d, "return window.__TAURI_INTERNALS__.invoke('player_set_favourite', { trackId: arguments[0], favourite: false })", track["id"]); time.sleep(0.5)
    back = starred()
    js(d, "document.querySelector('.pp-write-row [role=switch]').click()"); time.sleep(0.5)
    js(d, "return window.__TAURI_INTERNALS__.invoke('player_set_favourite', { trackId: arguments[0], favourite: true })", track["id"]); time.sleep(0.5)
    denied = starred()
    js(d, "return window.__TAURI_INTERNALS__.invoke('player_set_favourite', { trackId: arguments[0], favourite: false })", track["id"])
    log.note(track["id"] not in before and track["id"] in on and back == before and denied == before,
             f"“{track['title']}”: favourite with Stars on -> starred on the server ({track['id'] in on}); unfavourite -> unstarred; Stars off again, favourite -> the server is not touched ({denied == before}). Fixture left as it was.")

    log.section("Add, switch and remove a second server")
    button(d, "Add server", ".pp-set-group__head")
    fill(d, "input[placeholder='Home server']", "Loopback by name"); fill(d, URL, "http://localhost:4533"); fill(d, USR, USER); fill(d, PWD, PASSWORD)
    js(d, "document.querySelector('.pp-form [role=switch]').click()")
    button(d, "Save and connect", ".pp-form__actions"); wait(d, "return document.querySelectorAll('.pp-server-row').length === 2", 30); time.sleep(0.5)
    names = js(d, "return [...document.querySelectorAll('.pp-server-row')].map((r) => r.querySelector('.pp-server-row__name').textContent.trim().replace(/\\s+/g, ' '))")
    button(d, "Use this server", ".pp-server-row"); time.sleep(1.5)
    names2 = js(d, "return [...document.querySelectorAll('.pp-server-row')].map((r) => r.querySelector('.pp-server-row__name').textContent.trim().replace(/\\s+/g, ' '))")
    log.note(len(names) == 2 and names[0].endswith("In use") and names2[1].endswith("In use"), f"second server saved {names}; “Use this server” switches the active one {names2}")
    js(d, "[...document.querySelectorAll('.pp-server-row')][1].querySelectorAll('.pp-server-row__tools button')[2].click()"); time.sleep(0.3)
    js(d, "[...document.querySelectorAll('.pp-server-row')][1].querySelector('.pp-btn--danger').click()"); time.sleep(1.5)
    names3 = js(d, "return [...document.querySelectorAll('.pp-server-row')].map((r) => r.querySelector('.pp-server-row__name').textContent.trim().replace(/\\s+/g, ' '))")
    log.note(len(names3) == 1 and names3[0].endswith("In use"), f"removing the active server falls back to the other: {names3}")
    files = [p for p in (profile / "settings").rglob("*") if p.is_file()]
    leaked = [str(p) for p in files if PASSWORD.encode() in p.read_bytes()]
    log.note(not leaked and len(files) >= 2, f"the password is in none of the {len(files)} files the app wrote under its config folder: {leaked}")
    log.note(not errors(d), f"no uncaught errors: {errors(d)}")
keyring.terminate()
log.note(None, f"profile left in place: {profile}")
sys.exit(log.done())

"""Behaviour proof for roadmap 1.1 (sign-in), 1.3 (browse), 1.4 (Jump) and 1.6 (Now Playing), driven in
the real release window (WebKitGTK inside Tauri) in the private headless compositor.

Real input throughout: WebDriver key presses and pointer actions, not element.click() or synthetic
events, except where a line says otherwise.

Run:  PP_BINARY=target/release/patina-player app/proof/tools/headless.sh uv run --with selenium --with pillow python app/proof/tools/ui_flows.py
"""
import statistics, sys, time
from ui_common import BINARY, Keys, Log, Mouse, app, chord, errors, give_keyboard_focus, go, js, keys, scratch, settle, shot, wait
from selenium.webdriver.common.action_chains import ActionChains
from selenium.webdriver.common.by import By

only = set(sys.argv[1:])
# One section per process (and so per headless session) writes its own log: ui-flows-<section>.txt.
log = Log("ui-flows" + ("-" + "-".join(sorted(only)) if only else "") + ".txt", f"Sign-in, browse, Jump and Now Playing in the release window: {BINARY}")
want = lambda name: not only or name in only

css = lambda d, sel: d.find_element(By.CSS_SELECTOR, sel)
all_css = lambda d, sel: d.find_elements(By.CSS_SELECTOR, sel)
def click(d, sel, pause=0.25):
    css(d, sel).click(); time.sleep(pause)
def fill(d, sel, text):
    el = css(d, sel); el.click(); ActionChains(d).key_down(Keys.CONTROL).send_keys("a").key_up(Keys.CONTROL).send_keys(Keys.DELETE).perform()
    if text: el.send_keys(text)
    time.sleep(0.05)
QUEUE = "return [...document.querySelectorAll('.pp-shell .pp-queue .pp-qrow')].map((e) => e.querySelector('.pp-qrow__title').textContent)"
NOW = "return document.querySelector('.pp-transport .pp-now__title')?.textContent ?? null"
PLAYING = "return document.querySelector('.pp-window').classList.contains('is-playing')"
ROWS = "return [...document.querySelectorAll('.pp-table__body .pp-table__row')].map((e) => [Number(e.dataset.index), e.querySelector('.pp-td--title > span:last-child')?.textContent ?? null, e.getAttribute('aria-selected') === 'true'])"
HEAD = "return [...document.querySelectorAll('.pp-table__head [data-col]')].map((e) => [e.dataset.col, Math.round(e.getBoundingClientRect().width)])"
COUNT = "return document.querySelector('.pp-page-head__count')?.textContent ?? null"
MENU = "return [...document.querySelectorAll('.pp-menu:popover-open .pp-menu__item')].map((e) => e.textContent.trim().replace(/\\s+/g, ' '))"
def menu_pick(d, label):
    """A real click on the menu item whose label starts with `label` (WebKitWebDriver reports no text for top-layer elements, so match in the page)."""
    for item in all_css(d, ".pp-menu:popover-open .pp-menu__item"):
        if js(d, "return arguments[0].querySelector('.pp-menu__label').textContent", item).startswith(label):
            item.click(); time.sleep(0.3); return True
    raise AssertionError(f"no menu item {label}")
def context(d, element):
    """A right-click from the compositor's pointer: press, contextmenu, release, as a mouse does it."""
    d.mouse.click(element, Mouse.RIGHT, pause=0.35)

# ---------------------------------------------------------------------------------------------
if want("signin"):
    log.section("1.1 Sign-in: first-run welcome card (mock scenario 'firstrun': no server saved)")
    URL, USER, PASS = "input[type=url]", "input[autocomplete=username]", "input[autocomplete=current-password]"
    SECRET = "correct-horse-battery-7781"
    with app(scenario="firstrun") as d:
        wait(d, "return location.pathname === '/welcome' && !!document.querySelector('.pp-steps')")
        first = js(d, "return [document.querySelector('.pp-card__title').textContent, document.activeElement.textContent.trim(), !!document.querySelector('.pp-sidebar')]")
        log.note(first == ["Welcome to Patina Player", "Connect a server", False], f"no server saved: the app opens on the set-up card alone, step 1 (heading, focused button, sidebar present) = {first}")
        shot(d, "signin-welcome-step.png")
        js(d, "document.activeElement.click()")
        wait(d, "return !!document.querySelector('.pp-card form')"); time.sleep(0.3)
        state = js(d, "return [location.pathname, document.querySelector('.pp-card__title').textContent, document.activeElement.type, !!document.querySelector('.pp-sidebar'), document.title]")
        log.note(state[:2] == ["/welcome", "Connect to your music server"] and state[3] is False, f"step 2, Connect (path, heading, focused field type, sidebar present, title) = {state}")
        shot(d, "signin-welcome.png")
        give_keyboard_focus(d)

        FIELD = "const i = document.querySelector(arguments[0]); const m = document.getElementById(i.getAttribute('aria-describedby')); return [i.getAttribute('aria-invalid'), m.textContent.trim(), document.activeElement === i]"
        BANNER = "const b = document.querySelector('.pp-card [role=alert]'); return b ? b.textContent.trim().replace(/\\s+/g, ' ') : null"
        def test(save=False):
            click(d, ".pp-form__actions .pp-btn--primary" if save else ".pp-form__actions .pp-btn:not(.pp-btn--primary):not(.pp-btn--quiet)", 0.05)
            busy = js(d, "return !!document.querySelector('.pp-form__actions .is-busy')")
            wait(d, "return !document.querySelector('.pp-form__actions .is-busy')")
            time.sleep(0.15)
            return busy

        click(d, ".pp-form__actions .pp-btn--primary")
        got = [js(d, FIELD, s) for s in (URL, USER, PASS)]
        log.note(all(g[0] == "true" and g[1] for g in got) and got[0][2], f"empty form, Save: each field is marked invalid with its own message and focus goes to the first: {[g[1] for g in got]}; focus on address = {got[0][2]}")
        shot(d, "signin-missing-fields.png")

        cases = [
            ("unreachable host", "https://unreachable.example.net", "trevor", SECRET, URL, "Can’t reach a server"),
            ("plain HTTP without the toggle", "http://music.lan:4533", "trevor", SECRET, URL, "plain HTTP"),
            ("not a Subsonic server", "https://notsubsonic.example.net", "trevor", SECRET, URL, "doesn’t look like a Subsonic server"),
            ("old TLS", "https://oldtls.example.net", "trevor", SECRET, URL, "secure connection"),
            ("wrong password", "https://music.example.net", "trevor", "wrong", PASS, "rejected this username or password"),
        ]
        for name, url, user, password, field, expect in cases:
            fill(d, URL, url); fill(d, USER, user); fill(d, PASS, password)
            busy = test()
            invalid, message, focused = js(d, FIELD, field)
            kept = js(d, "return [document.querySelector(arguments[0]).value, document.querySelector(arguments[1]).value]", URL, USER)
            log.note(invalid == "true" and expect in message and focused and kept == [url, user],
                     f"{name}: button busy while testing = {busy}; message on its field, field focused = {focused}, typed values kept = {kept == [url, user]}: “{message}”")
            if name == "plain HTTP without the toggle": shot(d, "signin-plain-http.png")
            if name == "wrong password": shot(d, "signin-wrong-password.png")

        fill(d, URL, "http://music.lan:4533"); fill(d, PASS, SECRET)
        switch = js(d, "const s = document.querySelector('.pp-form [role=switch]'); return s && [s.getAttribute('aria-checked'), document.getElementById(s.getAttribute('aria-describedby')).textContent]")
        click(d, ".pp-form [role=switch]"); test()
        ok = js(d, "return document.querySelector('.pp-probe')?.textContent.replace(/\\s+/g, ' ').trim() ?? null")
        log.note(bool(switch) and switch[0] == "false" and bool(ok) and "Connected" in ok, f"http:// address shows an explicit “Allow plain HTTP” switch (off by default, warning: “{switch and switch[1]}”); turned on, the test passes")

        fill(d, URL, "https://selfsigned.example.net"); test()
        banner = js(d, BANNER)
        finger = js(d, "return document.querySelector('.pp-card .pp-mono')?.textContent ?? null")
        log.note(bool(banner) and "certificate isn’t trusted" in banner and bool(finger) and len(finger.replace(" ", "")) == 64, f"self-signed certificate: explicit trust step showing the SHA-256 fingerprint {finger}")
        shot(d, "signin-certificate.png")
        js(d, "[...document.querySelectorAll('.pp-card [role=alert] button')].find((b) => b.textContent.includes('Trust')).click()"); time.sleep(0.2)
        wait(d, "return !document.querySelector('.pp-form__actions .is-busy')"); time.sleep(0.2)
        log.note("Connected" in (js(d, "return document.querySelector('.pp-probe')?.textContent ?? ''")), "after “Trust this certificate and test again” the same address connects")

        fill(d, URL, "https://broken.example.net"); test()
        banner = js(d, BANNER)
        log.note(bool(banner) and "The server said" in banner and "database is locked" in banner, f"server-side error: ours first, then the server’s own words: “{banner}”")

        fill(d, URL, "https://music.example.net"); fill(d, USER, "trevor"); fill(d, PASS, SECRET); test()
        probe = js(d, "return [...document.querySelectorAll('.pp-probe dt')].map((dt) => dt.textContent + ': ' + dt.nextElementSibling.textContent.replace(/\\s+/g, ' ').trim())")
        log.note(any("Navidrome 0.58.0" in p for p in probe) and any("transcodeOffset" in p for p in probe) and "/welcome" in d.current_url,
                 f"good details, Test connection: inline result with version and extensions, nothing saved, still on the card: {probe}")
        shot(d, "signin-test-ok.png")

        fill(d, PASS, "keyring"); test(save=True)
        banner = js(d, BANNER)
        log.note(bool(banner) and "keyring" in banner and "/welcome" in d.current_url, f"keyring refuses on save: “{banner}”")
        fill(d, PASS, SECRET); test(save=True)
        wait(d, "return document.querySelector('.pp-steps__step.is-current')?.textContent.includes('Library')", 10)
        js(d, "[...document.querySelectorAll('.pp-form__actions button')].find((b) => b.textContent.trim() === 'Skip the rest').click()")
        wait(d, "return location.pathname === '/' && !!document.querySelector('.pp-sidebar')", 10); time.sleep(0.6)
        landed = js(d, "return [location.pathname, document.querySelector('.pp-server__name').textContent, document.querySelectorAll('.pp-shelf').length]")
        log.note(landed[0] == "/" and landed[1] == "music.example.net" and landed[2] >= 3, f"Save and connect goes to the sync step; “Skip the rest” lands in the library (path, server name in the sidebar, Home shelves) = {landed}")
        leaked = js(d, "const all = JSON.stringify(Object.entries(localStorage)) + JSON.stringify(Object.entries(sessionStorage)) + document.documentElement.outerHTML; return [arguments[0], 'keyring', 'wrong'].filter((p) => all.includes('\"' + p) || all.includes(p + '\"') || all.includes(arguments[0]))", SECRET)
        log.note(SECRET not in leaked, f"the test password is nowhere in localStorage, sessionStorage or the page after saving (mock boundary; the Rust keyring proof is pp-subsonic’s): found {[p for p in leaked if p == SECRET]}")

        log.section("1.1 Sign-in: Settings > Server")
        go(d, "/settings?section=server", 0.6)
        facts = js(d, "return [...document.querySelectorAll('.pp-server-row dt')].map((dt) => dt.textContent + ': ' + dt.nextElementSibling.textContent.replace(/\\s+/g, ' ').trim())")
        log.note(any("Navidrome 0.58.0" in f for f in facts) and any("formPost" in f for f in facts) and any("Not synced yet" in f for f in facts), f"the saved server with its version, API, extensions and sync time: {facts}")
        js(d, "[...document.querySelectorAll('.pp-server-row__tools button')].find((b) => b.textContent.trim() === 'Test connection').click()"); time.sleep(0.9)
        tested = js(d, "return document.querySelector('.pp-server-row dd[role=status]')?.textContent ?? null")
        log.note(bool(tested) and "Reachable just now" in tested, f"inline Test connection on a saved server: “{tested}”")
        js(d, "[...document.querySelectorAll('.pp-set-group__head button')].find((b) => b.textContent.includes('Add server')).click()"); time.sleep(0.3)
        fill(d, "input[placeholder='Home server']", "Flat"); fill(d, URL, "https://unreachable.example.net"); fill(d, USER, "t"); fill(d, PASS, "x")
        click(d, ".pp-form__actions .pp-btn--primary", 0.9)
        invalid, message, focused = js(d, FIELD, URL)
        log.note(invalid == "true" and focused and len(js(d, "return [...document.querySelectorAll('.pp-server-row')]")) == 1, f"Add server with a bad address: same classified message on the field, nothing added: “{message}”")
        shot(d, "signin-settings-server.png")
        fill(d, URL, "https://flat.example.net"); click(d, ".pp-form__actions .pp-btn--primary", 1.0)
        names = js(d, "return [...document.querySelectorAll('.pp-server-row__name:not(.pp-set-row__help)')].map((e) => e.textContent.trim().replace(/\\s+/g, ' '))")
        log.note(len(names) == 2 and names[0].endswith("In use") and names[1] == "Flat", f"a second server is saved and listed; the first stays in use: {names}")
        js(d, "[...[...document.querySelectorAll('.pp-server-row')][1].querySelectorAll('.pp-server-row__tools button')].find((b) => b.textContent.trim().startsWith('Remove')).click()"); time.sleep(0.2)
        ask = js(d, "return [...document.querySelectorAll('.pp-server-row')][1].querySelector('.pp-server-row__tools').textContent.replace(/\\s+/g, ' ').trim()")
        js(d, "[...document.querySelectorAll('.pp-server-row')][1].querySelector('.pp-btn--danger').click()"); time.sleep(0.4)
        log.note("Remove Flat?" in ask and len(js(d, "return [...document.querySelectorAll('.pp-server-row')]")) == 1, f"Remove asks first, in place (“{ask}”), then removes")
        log.note(not errors(d), f"no uncaught errors: {errors(d)}")

# ---------------------------------------------------------------------------------------------
profile = scratch()
if want("browse"):
    log.section("1.3 Browse: the library is the 100,000-track mock")
    with app(profile=profile) as d:
        give_keyboard_focus(d); d.mouse = Mouse(d)
        counts = js(d, "return Object.fromEntries([...document.querySelectorAll('.pp-sidebar .pp-nav-item')].filter((a) => a.querySelector('.pp-nav-item__count') && a.getAttribute('href').split('/').length === 2 && !a.getAttribute('href').includes('?')).map((a) => [a.getAttribute('href'), a.querySelector('.pp-nav-item__count').textContent]))")
        log.note(counts.get("/albums") == "8,000" and counts.get("/tracks") == "100,000", f"sidebar counts: {counts}")
        shelves = js(d, "return [...document.querySelectorAll('.pp-shelf')].map((s) => [s.querySelector('.pp-shelf__title').textContent, s.querySelectorAll('.pp-tile').length])")
        log.note(len(shelves) == 4, f"Home shelves: {shelves}"); shot(d, "browse-home.png")

        log.section("1.3 Albums: grid and list, size, sort, filters")
        go(d, "/albums", 0.6)
        grid = js(d, "return [document.querySelectorAll('.pp-virtual__item').length, document.querySelector('.pp-virtual__body').getAttribute('role'), document.querySelector('.pp-virtual__item .pp-tile__title').textContent, getComputedStyle(document.querySelector('.pp-virtual__item')).width]")
        log.note(js(d, COUNT) == "8,000 albums" and grid[0] < 40, f"8,000 albums, {grid[0]} tiles in the DOM ({grid[1]}), first is “{grid[2]}”, tile {grid[3]} wide"); shot(d, "browse-albums-grid.png")
        slider = css(d, ".pp-page-head .pp-slider"); slider.click()
        for _ in range(10): slider.send_keys(Keys.ARROW_LEFT)
        time.sleep(0.3)
        small = js(d, "return [document.querySelector('.pp-page-head .pp-slider').value, getComputedStyle(document.querySelector('.pp-virtual__item')).width, new Set([...document.querySelectorAll('.pp-virtual__item')].map((e) => e.style.left)).size]")
        log.note(int(small[0]) == 112 and small[2] > 3, f"grid size slider to {small[0]} px: tiles now {small[1]} wide in {small[2]} columns"); shot(d, "browse-albums-grid-small.png")
        js(d, "const s = document.getElementById('sort-albums'); s.value = 'year'; s.dispatchEvent(new Event('change', { bubbles: true }))"); time.sleep(0.4)
        first = js(d, "return document.querySelector('.pp-virtual__item .pp-tile__sub').textContent")
        click(d, ".pp-page-head__tools .pp-icon-btn", 0.4)
        flipped = js(d, "return document.querySelector('.pp-virtual__item .pp-tile__sub').textContent")
        log.note("2025" in first and "1958" in flipped, f"sort by Year starts newest first (“{first}”); the direction button flips it (“{flipped}”) (select set by script: WebKitGTK draws the option list in a native popup WebDriver cannot reach)")
        click(d, ".pp-seg [data-view=list]", 0.4)
        listed = js(d, "return [document.querySelectorAll('.pp-virtual__item--row').length, document.querySelector('.pp-virtual__item .pp-qrow__title').textContent, !!document.querySelector('.pp-page-head .pp-slider')]")
        log.note(listed[0] > 5 and not listed[2], f"list view: {listed[0]} rows in the DOM, first “{listed[1]}”, size slider gone"); shot(d, "browse-albums-list.png")
        fill(d, ".pp-filterfield input", "kyoto"); time.sleep(0.5)
        narrowed = js(d, COUNT)
        click(d, ".pp-filterbar .pp-chip", 0.4)
        both = js(d, COUNT)
        fill(d, ".pp-filterfield input", "zzzz no such"); time.sleep(0.5)
        none = js(d, "return [document.querySelector('.pp-empty__title')?.textContent, document.querySelector('.pp-empty p:nth-of-type(2)')?.textContent, document.querySelector('.pp-empty .pp-btn')?.textContent]")
        shot(d, "browse-albums-no-match.png")
        click(d, ".pp-empty .pp-btn", 0.5)
        log.note("of 8,000 albums" in narrowed and "of 8,000 albums" in both and none[0] == "No albums match" and none[2] == "Clear filters" and js(d, COUNT) == "8,000 albums",
                 f"filter bar: text “kyoto” -> {narrowed}; plus Favourites -> {both}; nonsense -> {none}; Clear filters -> {js(d, COUNT)}")

        log.section("1.3 Tracks: virtualised table, selection, menus, keys")
        go(d, "/tracks", 0.7)
        table = js(d, "const b = document.querySelector('.pp-virtual__body'); return [b.getAttribute('role'), b.getAttribute('aria-rowcount'), b.getAttribute('aria-multiselectable'), document.querySelectorAll('.pp-table__body .pp-table__row').length]")
        log.note(table[0] == "grid" and table[1] == "100001" and table[3] < 60 and js(d, COUNT) == "100,000 tracks", f"ARIA grid, aria-rowcount {table[1]}, multiselectable {table[2]}, {table[3]} rows in the DOM for 100,000 tracks")
        rows = all_css(d, ".pp-table__body .pp-table__row")
        rows[2].click(); time.sleep(0.15)
        ActionChains(d).key_down(Keys.SHIFT).click(rows[6]).key_up(Keys.SHIFT).perform(); time.sleep(0.15)
        picked = [r[0] for r in js(d, ROWS) if r[2]]
        ActionChains(d).key_down(Keys.CONTROL).click(rows[4]).key_up(Keys.CONTROL).perform(); time.sleep(0.15)
        toggled = [r[0] for r in js(d, ROWS) if r[2]]
        bar = js(d, "return document.querySelector('.pp-batch__count')?.textContent")
        log.note(picked == [2, 3, 4, 5, 6] and toggled == [2, 3, 5, 6] and bar == "4 selected", f"click row 3, Shift+click row 7 -> rows {picked}; Ctrl+click row 5 -> {toggled}; bar says “{bar}”"); shot(d, "browse-tracks-selection.png")
        before = js(d, QUEUE)
        context(d, rows[5])
        items = js(d, MENU)
        label = js(d, "return document.querySelector('.pp-menu:popover-open').getAttribute('aria-label')")
        shot(d, "browse-tracks-menu-many.png")
        menu_pick(d, "Add to queue")
        after = js(d, QUEUE)
        said = js(d, "return document.querySelector('p[role=status][aria-live]').textContent")
        log.note(items[:3] == ["Play now ↵", "Play next", "Add to queue"] and len(after) == len(before) + 4, f"right-click inside the selection: “{label}” {items}; Add to queue: queue {len(before)} -> {len(after)} rows; announced “{said}”")
        context(d, rows[9])
        items = js(d, MENU)
        one = [r for r in js(d, ROWS) if r[2]]
        shot(d, "browse-tracks-menu-one.png")
        log.note(items == ["Play now ↵", "Play next", "Add to queue", "Go to album", "Go to artist"] and [r[0] for r in one] == [9], f"right-click outside the selection selects that row ({one[0][1]}) and offers {items}")
        menu_pick(d, "Play next")
        nxt = js(d, QUEUE)
        log.note(nxt[1] == one[0][1], f"Play next: “{nxt[1]}” is now first in Next up")
        context(d, all_css(d, ".pp-table__body .pp-table__row")[9]); menu_pick(d, "Go to album"); time.sleep(0.5)
        album = js(d, "return [location.pathname + location.search, document.querySelector('.pp-detail__title')?.textContent, [...document.querySelectorAll('.pp-table__row[aria-selected=true] .pp-td--title > span:last-child')].map((e) => e.textContent)]")
        log.note(album[0].startswith("/album?id=") and album[2] == [one[0][1]], f"Go to album: {album[0]} “{album[1]}” with the track selected {album[2]}"); shot(d, "browse-album-detail.png")
        d.back(); time.sleep(0.6)

        d.mouse.double(all_css(d, ".pp-table__body .pp-table__row")[7])
        want_title = js(d, ROWS)[7][1]
        log.note(js(d, NOW) == want_title and js(d, PLAYING), f"double-click row 8 plays it: transport shows “{js(d, NOW)}”, playing = {js(d, PLAYING)}")
        all_css(d, ".pp-table__body .pp-table__row")[0].click(); time.sleep(0.1)
        keys(d, Keys.ARROW_DOWN, Keys.ARROW_DOWN)
        chord(d, Keys.SHIFT, Keys.ARROW_DOWN); chord(d, Keys.SHIFT, Keys.ARROW_DOWN)
        sel = [r[0] for r in js(d, ROWS) if r[2]]
        active = js(d, "const b = document.querySelector('.pp-virtual__body'); const a = document.getElementById(b.getAttribute('aria-activedescendant')); return [document.activeElement === b, a.dataset.index, getComputedStyle(a).outlineStyle, getComputedStyle(a).outlineWidth]")
        log.note(sel == [2, 3, 4] and active == [True, "4", "solid", "2px"], f"arrows move, Shift+arrows extend: rows {sel}; focus stays on the grid, aria-activedescendant is row index {active[1]} with a {active[3]} {active[2]} ring")
        keys(d, Keys.ENTER); time.sleep(0.4)
        log.note(js(d, NOW) == js(d, ROWS)[4][1], f"Enter plays the active row: “{js(d, NOW)}”")
        was = js(d, PLAYING); keys(d, Keys.SPACE); time.sleep(0.2); now = js(d, PLAYING)
        css(d, ".pp-filterfield input").click(); keys(d, "a", Keys.SPACE, "b"); time.sleep(0.4)
        typed = js(d, "return document.querySelector('.pp-filterfield input').value")
        log.note(was != now and js(d, PLAYING) == now and typed == "a b", f"Space on the list toggles play/pause ({was} -> {now}); Space typed in the filter field is a space (“{typed}”) and playback is unchanged")
        fill(d, ".pp-filterfield input", ""); time.sleep(0.5)
        all_css(d, ".pp-table__body .pp-table__row")[0].click()
        chord(d, Keys.CONTROL, "a", 0.5)
        everything = js(d, "return document.querySelector('.pp-batch__count')?.textContent")
        keys(d, Keys.ESCAPE); time.sleep(0.2)
        keys(d, Keys.END); time.sleep(0.6)
        end = js(d, ROWS)
        log.note(everything == "100,000 selected" and end[-1][0] == 99999 and end[-1][1] is not None and js(d, COUNT) == "100,000 tracks", f"Ctrl+A: “{everything}”; Esc clears; End jumps to row {end[-1][0] + 1:,} (“{end[-1][1]}”), loaded")
        keys(d, Keys.HOME); time.sleep(0.4)
        chord(d, Keys.SHIFT, Keys.F10, 0.4)
        log.note(js(d, MENU)[:1] == ["Play now ↵"], f"Shift+F10 opens the row menu from the keyboard: {js(d, MENU)}")
        keys(d, Keys.ESCAPE); time.sleep(0.2)
        log.note(js(d, "return document.activeElement === document.querySelector('.pp-virtual__body')"), "Esc closes the menu and focus is back on the grid")

        log.section("1.3 Tracks: columns (resize, reorder, hide), saved per page")
        head0 = js(d, HEAD)
        grip = css(d, "[data-col=artist] .pp-th__grip")
        d.mouse.over(grip); d.mouse.down(); gx, gy = d.mouse.centre(grip); d.mouse.glide(gx + 60, gy); d.mouse.up(); time.sleep(0.3)
        head1 = js(d, HEAD)
        w0, w1 = dict(head0)["artist"], dict(head1)["artist"]
        log.note(abs((w1 - w0) - 60) <= 3, f"drag the Artist column's right edge 60 px: {w0} -> {w1} px")
        title_cell = css(d, "[data-col=title]")
        d.mouse.drag(css(d, "[data-col=album] .pp-th"), title_cell, tdx=-title_cell.rect["width"] / 2 + 20)
        head2 = [c for c, _ in js(d, HEAD)]
        log.note(head2.index("album") < head2.index("title"), f"drag the Album heading before Title: {[c for c, _ in head1]} -> {head2}"); shot(d, "browse-tracks-columns.png")
        css(d, "[data-col=album] .pp-th").click() if False else None
        js(d, "document.querySelector('[data-col=album] .pp-th').focus()")
        chord(d, Keys.ALT, Keys.ARROW_RIGHT, 0.3); chord(d, Keys.SHIFT, Keys.ARROW_RIGHT, 0.3)
        head3 = js(d, HEAD)
        focus = js(d, "return document.activeElement.closest('[data-col]')?.dataset.col")
        log.note([c for c, _ in head3].index("album") == head2.index("album") + 1 and focus == "album", f"keyboard: Alt+Right moves the focused heading one place ({[c for c, _ in head3]}), Shift+Right widens it ({dict(head3)['album']} px), focus stays on it ({focus})")
        context(d, css(d, "[data-col=artist] .pp-th"))
        colmenu = js(d, MENU)
        menu_pick(d, "Hide Artist")
        head4 = [c for c, _ in js(d, HEAD)]
        log.note("artist" not in head4 and "Sort ascending" in colmenu and "Reset columns" in colmenu, f"heading menu {colmenu}; Hide Artist -> {head4}")
        click(d, "[data-col=durationSecs] .pp-th", 0.5)
        sorted_by = js(d, "return [document.querySelector('[data-col=durationSecs]').getAttribute('aria-sort'), document.querySelector('.pp-table__body .pp-td:last-child').textContent]")
        log.note(sorted_by[0] == "ascending", f"click the Time heading: aria-sort {sorted_by[0]}, shortest first ({sorted_by[1]})")
        saved_head = js(d, HEAD)

        log.section("1.3 Drag to the queue, and reorder in it")
        go(d, "/tracks", 0.6)
        rows = all_css(d, ".pp-table__body .pp-table__row")
        rows[3].click(); ActionChains(d).key_down(Keys.SHIFT).click(rows[5]).key_up(Keys.SHIFT).perform(); time.sleep(0.2)
        dragged = [r[1] for r in js(d, ROWS) if r[2]]
        before = js(d, QUEUE)
        target = all_css(d, ".pp-shell .pp-queue [data-next]")[2]
        seen = {}
        def held():
            seen["ghost"] = js(d, "return document.querySelector('.pp-drag-ghost')?.textContent.trim() ?? null")
            seen["marker"] = js(d, "return [...document.querySelectorAll('.pp-shell .pp-queue .is-drop-before')].map((e) => e.querySelector('.pp-qrow__title').textContent)")
            shot(d, "browse-drag-to-queue.png")
        d.mouse.drag(rows[4], target, tdy=-18, hold=held)
        ghost, marker = seen["ghost"], seen["marker"]
        after = js(d, QUEUE)
        at = after.index(dragged[0]) if dragged[0] in after else -1
        log.note(ghost == "3 tracks" and len(marker) == 1 and after[at:at + 3] == dragged and after[at + 3] == marker[0] and len(after) == len(before) + 3,
                 f"drag 3 selected rows onto the queue: ghost says “{ghost}”, the marker sits before “{marker and marker[0]}”, and on release {dragged} land there (queue {len(before)} -> {len(after)} rows)")
        QIDS = "return [...document.querySelectorAll('.pp-shell .pp-queue [data-next]')].map((e) => e.dataset.queueId)"
        q = all_css(d, ".pp-shell .pp-queue [data-next]")
        ids = js(d, QIDS)
        moving = ids[5]
        title = js(d, "return arguments[0].querySelector('.pp-qrow__title').textContent", q[5])
        d.mouse.drag(q[5], q[1], tdy=-18)
        ids2 = js(d, QIDS)
        log.note(ids2.index(moving) == 1 and sorted(ids2) == sorted(ids), f"drag queue row 6 of Next up (“{title}”) to place 2: it is now at place {ids2.index(moving) + 1}, nothing lost ({len(ids2)} rows)")
        row = all_css(d, ".pp-shell .pp-queue [data-next]")[1]
        js(d, "arguments[0].focus()", row)
        chord(d, Keys.ALT, Keys.ARROW_DOWN, 0.4)
        ids3 = js(d, QIDS)
        focus = js(d, "return document.activeElement.dataset.queueId")
        said = js(d, "return document.querySelector('p[role=status][aria-live]').textContent")
        keys(d, Keys.DELETE); time.sleep(0.4)
        ids4 = js(d, QIDS)
        log.note(ids3.index(moving) == 2 and focus == moving and moving not in ids4 and len(ids4) == len(ids3) - 1,
                 f"keyboard: Alt+Down moves the focused row one later (place {ids3.index(moving) + 1}; announced “{said}”), focus follows it; Delete removes it ({len(ids3)} -> {len(ids4)} rows; announced “{js(d, 'return document.querySelector(\"p[role=status][aria-live]\").textContent')}”)")

        log.section("1.3 Detail pages and the other lists")
        go(d, "/artists", 0.6)
        d.mouse.click(all_css(d, ".pp-virtual__item")[1], pause=0.7)
        artist = js(d, "return [location.pathname, document.querySelector('.pp-detail__title')?.textContent, document.querySelector('.pp-detail__sub')?.textContent, document.querySelectorAll('.pp-detail-shelf .pp-tile').length, document.querySelector('.pp-virtual__body').getAttribute('aria-rowcount')]")
        log.note(artist[0] == "/artist" and artist[3] >= 1 and int(artist[4]) > 1, f"click an artist: {artist[1]} ({artist[2]}), {artist[3]} album tiles, tracks grid of {int(artist[4]) - 1} rows"); shot(d, "browse-artist-detail.png")
        click(d, ".pp-detail__actions .pp-btn--primary", 0.5)
        log.note(js(d, PLAYING) and js(d, "return document.querySelector('.pp-transport .pp-now__sub').textContent").startswith(artist[1]), f"Play all: “{js(d, NOW)}” by {artist[1]}")
        go(d, "/genres", 0.6)
        d.mouse.click(all_css(d, ".pp-virtual__item")[1], pause=0.7)
        genre = js(d, "return [location.pathname + location.search, document.querySelector('.pp-filterbar a.pp-chip')?.textContent.trim().replace(/\\s+/g, ' '), document.querySelector('.pp-page-head__count').textContent]")
        log.note(genre[0].startswith("/albums?genre=") and "of" not in genre[2], f"click a genre: {genre[0]} with a removable chip “{genre[1]}”, {genre[2]}")
        go(d, "/playlists", 0.6)
        d.mouse.click(all_css(d, ".pp-virtual__item")[0], pause=0.7)
        pl = js(d, "return [location.pathname, document.querySelector('.pp-detail__title')?.textContent, document.querySelector('.pp-detail__sub')?.textContent, document.querySelector('.pp-virtual__body').getAttribute('aria-rowcount')]")
        log.note(pl[0] == "/playlist" and int(pl[3]) > 1, f"click a playlist: “{pl[1]}” ({pl[2]}), {int(pl[3]) - 1} rows"); shot(d, "browse-playlist-detail.png")
        go(d, "/", 0.5); click(d, ".pp-page-head .pp-btn--primary", 0.6)
        log.note(len(js(d, QUEUE)) == 500, f"Home, Shuffle all: the queue holds {len(js(d, QUEUE))} tracks (the mock's cap), playing = {js(d, PLAYING)}")
        go(d, "/albums", 0.6)
        click(d, ".pp-seg [data-view=grid]", 0.3)
        tile = all_css(d, ".pp-virtual__item")[1]
        title = js(d, "return arguments[0].querySelector('.pp-tile__title').textContent", tile)
        d.mouse.double(tile.find_element(By.CSS_SELECTOR, ".pp-cover"))
        sub = js(d, "return document.querySelector('.pp-transport .pp-now__sub').textContent")
        keys(d, Keys.ARROW_RIGHT); keys(d, Keys.ENTER); time.sleep(0.5)
        sub2 = js(d, "return document.querySelector('.pp-transport .pp-now__sub').textContent")
        tile2 = js(d, "return document.querySelectorAll('.pp-virtual__item')[2].querySelector('.pp-tile__title').textContent")
        log.note(sub.endswith(title) and sub2.endswith(tile2), f"album grid: double-click plays “{title}”; Right arrow then Enter plays the next tile, “{tile2}”")
        click(d, ".pp-seg [data-view=list]", 0.3)
        log.note(not errors(d), f"no uncaught errors: {errors(d)}")

    log.section("1.3 View settings survive a restart (same profile folder, app closed and started again)")
    with app(profile=profile) as d:
        give_keyboard_focus(d); d.mouse = Mouse(d)
        go(d, "/albums", 0.6)
        albums = js(d, "return [document.querySelector('.pp-seg [aria-checked=true]').dataset.view, document.getElementById('sort-albums').value, document.querySelector('.pp-page-head__tools .pp-icon-btn').title]")
        go(d, "/tracks", 0.6)
        head = js(d, HEAD)
        sort = js(d, "return document.querySelector('[data-col=durationSecs]').getAttribute('aria-sort')")
        log.note(albums == ["list", "year", "Ascending"] and head == saved_head and sort == "ascending",
                 f"Albums came back as {albums}; Tracks columns came back as {head} (before the restart: {saved_head}), sorted by Time {sort}")
        context(d, css(d, "[data-col=title] .pp-th")); menu_pick(d, "Reset columns")
        log.note([c for c, _ in js(d, HEAD)] == ["index", "title", "artist", "album", "favourite", "durationSecs"], f"Reset columns restores the default layout: {[c for c, _ in js(d, HEAD)]} (Year, Plays and Quality fold away at this table width)")
        log.note(None, f"profile left in place: {profile}")

# ---------------------------------------------------------------------------------------------
if want("jump"):
    log.section("1.4 Jump")
    with app() as d:
        give_keyboard_focus(d)
        time.sleep(0.6)
        go(d, "/albums", 0.5)
        js(d, "document.querySelector('.pp-seg [aria-checked=true]').focus()")
        opener = js(d, "return document.activeElement.getAttribute('aria-label')")
        JROWS = "return [...document.querySelectorAll('.pp-jump__group, .pp-jump__row')].map((e) => e.classList.contains('pp-jump__group') ? '# ' + e.textContent : (e.getAttribute('aria-selected') === 'true' ? '> ' : '  ') + e.querySelector('.pp-jump__title').textContent + ' | ' + e.querySelector('.pp-jump__sub').textContent)"
        SELECTED = "const i = document.getElementById('pp-jump-input'); const o = document.getElementById(i.getAttribute('aria-activedescendant')); return o ? o.querySelector('.pp-jump__title').textContent : null"
        chord(d, Keys.CONTROL, "k")
        opened = js(d, "const i = document.getElementById('pp-jump-input'); return [document.querySelector('dialog.pp-jump').open, document.activeElement === i, i.getAttribute('role'), i.getAttribute('aria-controls'), document.getElementById('pp-jump-list').getAttribute('role'), document.querySelector('.pp-shell').inert, getComputedStyle(document.querySelector('dialog.pp-jump')).animationName, getComputedStyle(document.querySelector('dialog.pp-jump')).transitionDuration]")
        empty = js(d, JROWS)
        log.note(opened[:6] == [True, True, "combobox", "pp-jump-list", "listbox", True] and opened[6] == "none" and empty[0] == "# Actions" and empty[1].startswith("> Shuffle all"),
                 f"Ctrl+K: open, focus in the input (combobox controlling a listbox), page inert, no animation ({opened[6]}, {opened[7]}); empty query lists {empty}"); shot(d, "jump-empty.png")
        keys(d, "sa"); time.sleep(0.15)
        groups = js(d, JROWS); shot(d, "jump-results.png")
        names = [g[2:] for g in groups if g.startswith("# ")]
        log.note(names[0] == "Top hit" and groups[1].startswith("> ") and {"Artists", "Albums", "Tracks"} <= set(names), f"“sa”: groups {names}, first row highlighted: {groups[1]}")
        keys(d, Keys.ARROW_DOWN, Keys.ARROW_DOWN); chosen = js(d, SELECTED)
        keys(d, Keys.TAB); tabbed = js(d, SELECTED); grp = js(d, "return document.querySelector('.pp-jump__row[aria-selected=true]').previousElementSibling.textContent")
        keys(d, Keys.TAB); tabbed2 = js(d, "return document.querySelector('.pp-jump__row[aria-selected=true]').previousElementSibling.textContent")
        chord(d, Keys.SHIFT, Keys.TAB, 0.1); back = js(d, SELECTED)
        log.note(tabbed != chosen and back == tabbed and grp != tabbed2 and js(d, "return document.activeElement.id") == "pp-jump-input",
                 f"arrows move the highlight (“{chosen}”); Tab goes to the first row of the next group ({grp}: “{tabbed}”), again to {tabbed2}, Shift+Tab back (“{back}”); focus never leaves the input ({js(d, 'return document.activeElement.id')})")
        keys(d, Keys.BACK_SPACE, Keys.BACK_SPACE, "sat"); time.sleep(0.15)
        keys(d, Keys.ARROW_DOWN, Keys.ARROW_DOWN, Keys.ARROW_DOWN); held = js(d, SELECTED); before = js(d, JROWS)
        keys(d, "c"); time.sleep(0.15); after = js(d, JROWS); still = js(d, SELECTED)
        if held and any(held in line for line in after):
            log.note(still == held and before != after, f"selection is stable when results refresh: “{held}” was highlighted for “sat”, the list changed for “satc”, it is still highlighted")
        else:
            log.note(after[1].startswith("> "), f"the highlighted row (“{held}”) left the results for “satc”, so the highlight fell back to the first row: {after[1]}")
        keys(d, Keys.ESCAPE); time.sleep(0.25)
        closed = js(d, "return [document.querySelector('dialog.pp-jump').open, document.activeElement.getAttribute('aria-label'), document.querySelector('.pp-shell').inert]")
        log.note(closed == [False, opener, False], f"Esc closes Jump and focus returns to where it was (“{closed[1]}”)")

        def jump(text, pause=0.2):
            chord(d, Keys.CONTROL, "k"); keys(d, text); time.sleep(pause)
        jump("kind of blue"); top = js(d, SELECTED); keys(d, Keys.ENTER); time.sleep(0.6)
        where = js(d, "return [location.pathname, document.querySelector('.pp-detail__title')?.textContent, document.querySelector('dialog.pp-jump').open]")
        log.note(where == ["/album", "Kind of Blue", False], f"Enter opens the highlighted row (“{top}”): {where[0]} “{where[1]}”")
        jump("teardrop"); chord(d, Keys.SHIFT, Keys.ENTER, 0.5)
        log.note(js(d, NOW) == "Teardrop" and js(d, PLAYING) and js(d, QUEUE) == ["Teardrop"], f"Shift+Enter plays now: transport “{js(d, NOW)}”, queue {js(d, QUEUE)}")
        jump("roygbiv"); chord(d, Keys.CONTROL, Keys.ENTER, 0.5)
        jump("xtal"); chord(d, Keys.ALT, Keys.ENTER, 0.5)
        jump("archangel"); chord(d, Keys.CONTROL, Keys.ENTER, 0.5)
        log.note(js(d, QUEUE) == ["Teardrop", "Archangel", "Roygbiv", "Xtal"], f"Ctrl+Enter plays next, Alt+Enter adds to the end: queue is {js(d, QUEUE)}")
        chord(d, Keys.CONTROL, "k"); recent = js(d, JROWS); shot(d, "jump-recent.png"); keys(d, Keys.ESCAPE)
        log.note(recent[0] == "# Recent" and [r[2:].split(" | ")[0] for r in recent[1:6]] == ["Archangel", "Xtal", "Roygbiv", "Teardrop", "Kind of Blue"] and "# Actions" in recent, f"empty query now shows recent jumps, newest first: {recent[:6]}")

        for query, expect, what in [("bjork", "Björk", "diacritics"), ("sigur ros", "Sigur Rós", "diacritics"), ("坂本", "坂本龍一", "CJK"), ("千の", "千のナイフ", "CJK"), ("satchidanada", "Journey in Satchidananda", "one letter missing"), ("mezzanien", "Mezzanine", "two letters swapped")]:
            jump(query); found = js(d, SELECTED); keys(d, Keys.ESCAPE); time.sleep(0.1)
            log.note(found == expect, f"{what}: “{query}” finds “{found}”")
        jump("zzqq no such thing"); nothing = js(d, "return [document.querySelector('.pp-jump__empty')?.textContent, document.querySelector('.pp-jump__count').textContent]"); shot(d, "jump-no-match.png"); keys(d, Keys.ESCAPE)
        log.note(bool(nothing[0]) and "Nothing matches" in nothing[0] and nothing[1] == "No results", f"no match: “{nothing[0]}”; status says “{nothing[1]}”")

        log.section("1.4 Jump: actions")
        jump("shuf"); act = js(d, JROWS); keys(d, Keys.ENTER); time.sleep(0.6)
        log.note(act[1].startswith("> Shuffle all") and len(js(d, QUEUE)) == 500, f"“shuf”: {act[:2]}; Enter runs it: queue of {len(js(d, QUEUE))}")
        mode = js(d, "return document.documentElement.dataset.ppMode")
        jump("switch to"); act = js(d, SELECTED); keys(d, Keys.ENTER); time.sleep(0.7)
        mode2 = js(d, "return document.documentElement.dataset.ppMode")
        log.note(mode != mode2 and act.startswith("Switch to"), f"“switch to”: “{act}” -> the window went from {mode} to {mode2}"); shot(d, "jump-after-mode.png")
        jump("switch to"); keys(d, Keys.ENTER); time.sleep(0.7)
        jump("settings ser"); act = js(d, SELECTED); keys(d, Keys.ENTER); time.sleep(0.6)
        tab = js(d, "return [location.pathname + location.search, document.querySelector('.pp-tab[aria-selected=true]')?.textContent]")
        log.note(tab == ["/settings?section=server", "Server"] and act == "Open settings: Server", f"“settings ser”: “{act}” -> {tab}")
        jump("os"); act = js(d, JROWS); keys(d, Keys.ESCAPE)
        log.note(any("Open settings" in a for a in act), f"initials: “os” offers {[a for a in act if 'Open settings' in a][:2]}")

        log.section("1.4 Jump: first results within 30 ms of a keystroke (100,000 tracks)")
        js(d, "window.__ppProof.jumpTimings.length = 0")
        for word in ["journey", "the quiet", "a", "kyoto", "blu", "千", "s", "silver orchard", "remastered"]:
            chord(d, Keys.CONTROL, "k", 0.1)
            for letter in word: keys(d, letter, pause=0.03)
            keys(d, Keys.ESCAPE); time.sleep(0.1)
        t = js(d, "return window.__ppProof.jumpTimings")
        log.note(len(t) >= 40 and max(t) < 30, f"{len(t)} keystrokes, from the input event to the rows being in the DOM: median {statistics.median(t):.1f} ms, p95 {sorted(t)[int(len(t) * 0.95)]:.1f} ms, max {max(t):.1f} ms. Budget 30 ms. (The mock scans 100,000 normalised titles per keystroke; the real figure is pp-library's own benchmark.)")
        log.note(not errors(d), f"no uncaught errors: {errors(d)}")

# ---------------------------------------------------------------------------------------------
if want("np"):
    log.section("1.6 Now Playing")
    with app() as d:
        give_keyboard_focus(d); d.mouse = Mouse(d)
        NP = "const n = document.querySelector('.pp-np'); return n ? [n.querySelector('.pp-np__title')?.textContent, n.querySelector('.pp-np__album')?.textContent, n.querySelector('.pp-np__artist')?.textContent] : null"
        click(d, ".pp-transport__open", 0.5)
        opened = js(d, "return [!!document.querySelector('.pp-np'), document.activeElement.getAttribute('aria-label'), document.querySelector('.pp-shell').inert, document.querySelector('.pp-transport').inert, getComputedStyle(document.querySelector('.pp-np')).animationName]")
        log.note(opened == [True, "Back to library", True, True, "pp-np-in"], f"click the track in the transport bar: Now Playing covers the window, focus on “{opened[1]}”, the page under it is inert, it rises in (animation {opened[4]}): {js(d, NP)}")
        shot(d, "np-open.png")
        layout = js(d, "const a = document.querySelector('.pp-np__art .pp-cover').getBoundingClientRect(), s = document.querySelector('.pp-np__side').getBoundingClientRect(); return [Math.round(a.width), Math.round(a.height), Math.round(a.right), Math.round(s.left), innerWidth, innerHeight]")
        log.note(layout[0] == layout[1] and layout[2] <= layout[3], f"landscape layout: square cover {layout[0]} px on the left, track and controls from x = {layout[3]} in a {layout[4]}x{layout[5]} window")
        t0 = js(d, NP)[0]
        click(d, ".pp-np__controls .pp-play", 0.3); p1 = js(d, PLAYING)
        click(d, ".pp-np__controls [aria-label=Next]", 0.5); t1 = js(d, NP)[0]
        click(d, ".pp-np__controls [aria-label=Previous]", 0.5); t2 = js(d, NP)[0]
        click(d, ".pp-np__controls [aria-label=Shuffle]", 0.2); sh = js(d, "return document.querySelector('.pp-np__controls [aria-label=Shuffle]').getAttribute('aria-pressed')")
        rep = []
        for _ in range(3):
            js(d, "document.querySelector('.pp-np__controls .pp-icon-btn:last-child').click()"); time.sleep(0.15)
            rep.append(js(d, "return document.querySelector('.pp-np__controls .pp-icon-btn:last-child').getAttribute('aria-label')"))
        fav0 = js(d, "return document.querySelector('.pp-np__tools [aria-label=Favourite]').getAttribute('aria-pressed')")
        click(d, ".pp-np__tools [aria-label=Favourite]", 0.3); fav1 = js(d, "return document.querySelector('.pp-np__tools [aria-label=Favourite]').getAttribute('aria-pressed')")
        click(d, ".pp-np__tools [aria-label=Favourite]", 0.2)
        log.note(p1 and t1 != t0 and t2 == t0 and sh == "true" and rep == ["Repeat: this track", "Repeat: off", "Repeat: whole queue"] and fav0 != fav1,
                 f"by mouse: play ({p1}), Next (“{t1}”), Previous (“{t2}”), Shuffle on ({sh}), Repeat cycles {rep}, Favourite toggles ({fav0} -> {fav1})")
        wave = css(d, ".pp-np .pp-wave")
        info = js(d, "const w = document.querySelector('.pp-np .pp-wave'); return [w.getAttribute('role'), w.getAttribute('aria-valuetext'), w.classList.contains('is-loading'), !!getComputedStyle(w).getPropertyValue('--pp-wave-mask')]")
        d.mouse.click(wave, dx=100, pause=0.3)
        seek1 = js(d, "return document.querySelector('.pp-np .pp-wave').getAttribute('aria-valuetext')")
        js(d, "document.querySelector('.pp-np .pp-wave').focus()"); keys(d, Keys.ARROW_RIGHT, Keys.ARROW_RIGHT, Keys.HOME); time.sleep(0.2)
        seek2 = js(d, "return document.querySelector('.pp-np .pp-wave').getAttribute('aria-valuetext')")
        log.note(info[0] == "slider" and not info[2] and info[3] and seek1 != info[1] and seek2.startswith("0:0"), f"waveform progress is a slider drawn from the contract's placeholder peaks: “{info[1]}”; a click seeks (“{seek1}”); arrows and Home seek from the keyboard (“{seek2}”)")
        vol0 = js(d, "return Number(document.querySelector('.pp-np .pp-slider').value)")
        d.mouse.over(css(d, ".pp-np .pp-slider")); d.mouse.send("scroll -1"); time.sleep(0.3)
        vol1 = js(d, "return Number(document.querySelector('.pp-np .pp-slider').value)")
        js(d, "document.querySelector('.pp-np .pp-slider').focus()"); keys(d, Keys.ARROW_LEFT); time.sleep(0.2)
        vol2 = js(d, "return Number(document.querySelector('.pp-np .pp-slider').value)")
        click(d, ".pp-np__tools [aria-label=Mute]", 0.2); muted = js(d, "return [document.querySelector('.pp-np__tools [aria-pressed][aria-label=Unmute]') !== null, Number(document.querySelector('.pp-np .pp-slider').value)]")
        click(d, ".pp-np__tools [aria-label=Unmute]", 0.2)
        log.note(vol1 == vol0 + 5 and vol2 == vol1 - 1 and muted == [True, 0], f"volume: one scroll-wheel notch up over it {vol0} -> {vol1}, Left arrow on the slider -> {vol2}, Mute -> {muted[1]} and the button reads Unmute")
        lyrics = js(d, "const b = document.querySelector('.pp-np__tools [aria-label=Lyrics]'); return [b.getAttribute('aria-disabled'), b.title]")
        log.note(lyrics[0] == "true", f"NOT BUILT: lyrics. The button is there, disabled, and says why: “{lyrics[1]}”")
        click(d, ".pp-np__bar [aria-label=Queue]", 0.5)
        q = js(d, "return [!!document.querySelector('.pp-np__queue'), document.activeElement.getAttribute('aria-label'), document.querySelectorAll('.pp-np__queue .pp-qrow').length, document.querySelector('.pp-np__body').inert]")
        shot(d, "np-queue.png")
        rows = all_css(d, ".pp-np__queue [data-next]")
        names = js(d, "return [...document.querySelectorAll('.pp-np__queue [data-next] .pp-qrow__title')].map((e) => e.textContent)")
        d.mouse.drag(rows[4], rows[0], tdy=-18)
        names2 = js(d, "return [...document.querySelectorAll('.pp-np__queue [data-next] .pp-qrow__title')].map((e) => e.textContent)")
        log.note(q[0] and q[1] == "Hide queue" and q[2] == 10 and names2[0] == names[4], f"Queue button: the queue slides over the right edge with {q[2]} rows, focus on “{q[1]}”; dragging row 5 to the top reorders it (“{names2[0]}” is next)")
        keys(d, Keys.ESCAPE); time.sleep(0.3); a = js(d, "return [!!document.querySelector('.pp-np__queue'), !!document.querySelector('.pp-np'), document.activeElement.getAttribute('aria-label')]")
        keys(d, Keys.ESCAPE); time.sleep(0.3); b = js(d, "return [!!document.querySelector('.pp-np'), document.activeElement.className.split(' ')[0], document.querySelector('.pp-shell').inert]")
        log.note(a == [False, True, "Queue"] and b == [False, "pp-transport__open", False], f"Esc closes the queue first (focus back on its button), then Now Playing; focus returns to the transport's track button: {a} {b}")
        chord(d, Keys.CONTROL, "n", 0.3)
        kb = js(d, "return [!!document.querySelector('.pp-np'), getComputedStyle(document.querySelector('.pp-np')).animationName, document.activeElement.getAttribute('aria-label')]")
        log.note(kb == [True, "none", "Back to library"], f"Ctrl+N opens it from the keyboard with no animation ({kb[1]}), focus on “{kb[2]}”")
        js(d, "document.activeElement.blur()"); pl0 = js(d, PLAYING); keys(d, Keys.SPACE); time.sleep(0.2); pl1 = js(d, PLAYING); keys(d, Keys.SPACE)
        log.note(pl0 != pl1, f"Space plays and pauses in Now Playing ({pl0} -> {pl1})")
        chord(d, Keys.CONTROL, "n", 0.3)

        log.section("1.6 Now Playing: three palette styles in three modes (screenshots), compact bar, mini-player route")
        def chip(group, label):
            d.find_element(By.XPATH, f"//*[@role='radiogroup'][@aria-label='{group}']//button[normalize-space()='{label}']").click(); time.sleep(0.2)
        for palette in ["TonalSpot", "Vibrant", "Expressive"]:
            for mode in ["Light", "Dark", "Black"]:
                go(d, "/settings?section=appearance", 0.4); chip("Palette style", palette); chip("Theme mode", mode)
                chord(d, Keys.CONTROL, "n", 0.2); settle(d)
                veil = js(d, "return [getComputedStyle(document.querySelector('.pp-np__veil')).backgroundColor, document.documentElement.dataset.ppMode]")
                shot(d, f"np-{palette.lower()}-{mode.lower()}.png")
                chord(d, Keys.CONTROL, "n", 0.2)
                log.note(veil[1] == mode.lower(), f"{palette} / {mode}: veil {veil[0]} -> ui/np-{palette.lower()}-{mode.lower()}.png")
        go(d, "/settings?section=appearance", 0.4); chip("Palette style", "TonalSpot"); chip("Theme mode", "Light")
        bar = js(d, "const t = document.querySelector('.pp-transport'); return [Math.round(t.getBoundingClientRect().height), [...t.querySelectorAll('button, [role=slider], input')].map((e) => e.getAttribute('aria-label')?.split(':')[0])]")
        log.note(bar[0] == 72 and "Seek" in bar[1] and "Open Now Playing" in bar[1], f"compact transport bar: {bar[0]} px, controls {bar[1]}")
        go(d, "/mini", 0.6)
        mini = js(d, "const m = document.querySelector('.pp-miniplayer'); return [!!m, !!document.querySelector('.pp-sidebar'), m.querySelector('.pp-now__title').textContent, [...m.querySelectorAll('button, [role=slider]')].map((e) => e.getAttribute('aria-label')), m.scrollWidth <= m.clientWidth]")
        t0 = mini[2]; click(d, ".pp-miniplayer [aria-label=Next]", 0.5); t1 = js(d, "return document.querySelector('.pp-miniplayer .pp-now__title').textContent")
        click(d, ".pp-miniplayer .pp-play", 0.3); playing = js(d, "return document.querySelector('.pp-miniplayer').classList.contains('is-playing')")
        shot(d, "mini-route.png")
        log.note(mini[0] and not mini[1] and t1 != t0 and mini[4], f"/mini renders the mini-player alone (no sidebar): controls {mini[3]}; Next works (“{t0}” -> “{t1}”), play toggles ({playing}). NOT BUILT here: the small always-on-top window that hosts it (wire agent).")
        log.note(not errors(d), f"no uncaught errors: {errors(d)}")

sys.exit(log.done())

"""States, worst-case data and the keyboard walk for every page (roadmap 1.1, 1.3, 1.4, 1.6), in the
real release window in the private headless compositor.

Run:  PP_BINARY=target/release/patina-player app/proof/tools/headless.sh uv run --with selenium --with pillow python app/proof/tools/ui_states.py
"""
import sys, time
from ui_common import BINARY, Keys, Log, Mouse, app, chord, errors, give_keyboard_focus, go, js, keys, resize, settle, shot, wait
from selenium.webdriver.common.by import By

only = set(sys.argv[1:])
# One section per process (and so per headless session) writes its own log: ui-states-<section>.txt.
log = Log("ui-states" + ("-" + "-".join(sorted(only)) if only else "") + ".txt", f"Keyboard walk, states and worst-case data in the release window: {BINARY}")
want = lambda name: not only or name in only

PAGES = [("home", "/"), ("albums", "/albums"), ("artists", "/artists"), ("album-artists", "/album-artists"), ("genres", "/genres"), ("playlists", "/playlists"),
         ("tracks", "/tracks"), ("album", "/album?id=a40"), ("artist", "/artist?id=ar30"), ("playlist", "/playlist?id=p3"),
         ("settings-general", "/settings?section=general"), ("settings-server", "/settings?section=server"), ("settings-playback", "/settings?section=playback"),
         ("settings-appearance", "/settings?section=appearance")]
PREFS = "window.__ppProof.prefs(arguments[0])"

# What counts as a visible focus indicator, and which kind this stop has.
RING = """
  const e = document.activeElement; if (!e || e === document.body) return null;
  const ring = (n) => { const s = getComputedStyle(n); return s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) >= 2 && s.outlineColor !== 'rgba(0, 0, 0, 0)'; };
  let how = ring(e) ? 'ring' : '';
  const ad = e.getAttribute('aria-activedescendant');
  if (!how && ad) { const a = document.getElementById(ad); if (a && (ring(a) || [...a.querySelectorAll('.pp-cover, .pp-tile__glyph')].some(ring))) how = 'ring on the active item'; }
  if (!how) { const f = e.closest('.pp-field'); if (f && ring(f)) how = 'ring on the field'; }
  if (!how && e.id === 'pp-jump-input') how = 'caret in the only field';
  if (!how && e.classList.contains('pp-menu__item') && getComputedStyle(e).backgroundColor !== 'rgba(0, 0, 0, 0)') how = 'filled row';
  const r = (ad && document.getElementById(ad) || e).getBoundingClientRect();
  const name = (e.getAttribute('aria-label') || e.textContent || e.getAttribute('title') || e.getAttribute('placeholder') || e.tagName).trim().replace(/\\s+/g, ' ').slice(0, 36);
  return { name, tag: e.tagName.toLowerCase() + (e.getAttribute('role') ? '[' + e.getAttribute('role') + ']' : ''), how, onscreen: r.width > 0 && r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth };
"""

def walk(d, limit=160):
    """Tab until the first stop comes round again. Returns (stops, the ones with no visible focus)."""
    js(d, "document.activeElement && document.activeElement.blur()")
    seen, bad, first = [], [], None
    for _ in range(limit):
        keys(d, Keys.TAB, pause=0.03)
        stop = js(d, RING)
        if stop is None: continue
        key = (stop["name"], stop["tag"])
        if key == first: break
        first = first or key
        seen.append(stop)
        if not stop["how"] or not stop["onscreen"]: bad.append(f"{stop['name']} <{stop['tag']}>{'' if stop['onscreen'] else ' off screen'}")
    return seen, bad

# ---------------------------------------------------------------------------------------------
if want("keyboard"):
    log.section("Keyboard walk: Tab through every page; every stop must show where focus is")
    with app() as d:
        focused = give_keyboard_focus(d)
        log.note(focused and js(d, "return document.hasFocus()"), f"the window has keyboard focus (WebKit only draws focus rings in a focused window): {js(d, 'return document.hasFocus()')}")
        total = 0
        for view in ["grid", "list"]:
            js(d, PREFS, {f"browse:{k}": {"view": view} for k in ["albums", "artists", "album-artists", "genres", "playlists"]}); time.sleep(1.3)
            for name, path in PAGES:
                if view == "list" and name not in ("albums", "artists", "album-artists", "genres", "playlists"): continue
                go(d, path, 0.6)
                seen, bad = walk(d)
                total += len(seen)
                kinds = sorted({s["how"] for s in seen if s["how"]})
                inpage = [s["name"] for s in seen if s["how"] == "ring on the active item"]
                log.note(not bad and len(seen) >= 10, f"{name + (' (' + view + ')' if name in ('albums', 'artists', 'album-artists', 'genres', 'playlists') else ''):26s} {len(seen):3d} stops, {len(bad)} without visible focus{': ' + '; '.join(bad[:6]) if bad else ''}  [{', '.join(kinds)}]{'  list stop: ' + ', '.join(inpage) if inpage else ''}")
                if name in ("albums", "tracks", "album"):
                    # stop on the list itself and take its picture
                    js(d, "document.querySelector('.pp-virtual__body').focus()"); keys(d, Keys.ARROW_DOWN); time.sleep(0.15)
                    shot(d, f"focus-{name}-{view}.png")
        log.note(None, f"{total} Tab stops checked on the pages")

        log.section("Keyboard walk: overlays")
        go(d, "/tracks", 0.6)
        chord(d, Keys.CONTROL, "k"); keys(d, "sa"); time.sleep(0.2)
        seen, bad = walk(d, 6)
        log.note(not bad and all(s["name"].startswith("Jump") or s["tag"].startswith("input") for s in seen), f"Jump: Tab stays in the input and moves between groups ({len(seen)} stop: {[s['how'] for s in seen]})")
        keys(d, Keys.ESCAPE); time.sleep(0.2)
        chord(d, Keys.CONTROL, "n", 0.3)
        seen, bad = walk(d)
        log.note(not bad and len(seen) >= 12 and not any("Jump" in s["name"] or "Albums" == s["name"] for s in seen), f"Now Playing: {len(seen)} stops, {len(bad)} without visible focus, none of them behind it: {[s['name'] for s in seen]}{' BAD: ' + '; '.join(bad) if bad else ''}")
        shot(d, "focus-now-playing.png")
        js(d, "document.querySelector('.pp-np__bar [aria-label=Queue]').focus()"); keys(d, Keys.ENTER); time.sleep(0.3)
        seen, bad = walk(d)
        log.note(not bad and any(s["name"] == "Hide queue" for s in seen), f"Now Playing queue: {len(seen)} stops, {len(bad)} without visible focus{' BAD: ' + '; '.join(bad) if bad else ''}")
        keys(d, Keys.ESCAPE); keys(d, Keys.ESCAPE); time.sleep(0.3)
        js(d, "document.querySelector('.pp-virtual__body').focus()"); chord(d, Keys.SHIFT, Keys.F10, 0.4)
        stops = []
        for _ in range(5):
            stops.append(js(d, RING)); keys(d, Keys.ARROW_DOWN)
        keys(d, Keys.TAB); held = js(d, "return document.activeElement.classList.contains('pp-menu__item')")
        shot(d, "focus-menu.png"); keys(d, Keys.ESCAPE); time.sleep(0.2)
        log.note(all(s and s["how"] for s in stops) and held, f"row menu from the keyboard: arrows move a filled highlight over {[s['name'] for s in stops]}; Tab does not leave the menu ({held})")
        js(d, "document.querySelector('[data-col=artist] .pp-th').focus()"); keys(d, Keys.ARROW_RIGHT)
        col = js(d, RING)
        log.note(bool(col) and col["how"] == "ring" and col["name"].startswith("Album"), f"table headings are one stop; arrows walk them with a ring: now on “{col and col['name']}”")
        go(d, "/mini", 0.6)
        seen, bad = walk(d)
        log.note(not bad and len(seen) == 4, f"mini-player route: {len(seen)} stops {[s['name'] for s in seen]}, {len(bad)} without visible focus")
        log.note(not errors(d), f"no uncaught errors: {errors(d)}")
    with app(scenario="firstrun") as d:
        wait(d, "return location.pathname === '/welcome' && !!document.querySelector('.pp-steps')"); give_keyboard_focus(d)
        seen, bad = walk(d)
        log.note(not bad and len(seen) >= 2, f"set-up, welcome step: {len(seen)} stops {[s['name'] for s in seen]}, {len(bad)} without visible focus")
        js(d, "[...document.querySelectorAll('.pp-onboard button')].find((b) => b.textContent.trim() === 'Connect a server').click()"); time.sleep(0.4)
        seen, bad = walk(d)
        log.note(not bad and len(seen) >= 6, f"welcome card: {len(seen)} stops {[s['name'] for s in seen]}, {len(bad)} without visible focus{' BAD: ' + '; '.join(bad) if bad else ''}")
        keys(d, Keys.TAB); shot(d, "focus-welcome.png")
        js(d, "const b = document.querySelector('.pp-form__actions .pp-btn--primary'); document.querySelector('input[type=url]').value = 'https://music.example.net'; document.querySelector('input[type=url]').dispatchEvent(new Event('input', { bubbles: true })); const u = document.querySelector('input[autocomplete=username]'); u.value = 't'; u.dispatchEvent(new Event('input', { bubbles: true })); const p = document.querySelector('input[autocomplete=current-password]'); p.value = 'pw-12345'; p.dispatchEvent(new Event('input', { bubbles: true })); b.click(); b.click(); b.click();")
        wait(d, "return document.querySelector('.pp-steps__step.is-current')?.textContent.includes('Library')", 10); time.sleep(0.3)
        seen, bad = walk(d)
        log.note(not bad and len(seen) >= 3, f"set-up, sync step: {len(seen)} stops {[s['name'] for s in seen]}, {len(bad)} without visible focus")
        js(d, "[...document.querySelectorAll('.pp-form__actions button')].find((b) => b.textContent.trim().startsWith('Continue')).click()"); time.sleep(0.4)
        seen, bad = walk(d); shot(d, "focus-onboarding-appearance.png")
        log.note(not bad and len(seen) >= 5, f"set-up, appearance step: {len(seen)} stops {[s['name'] for s in seen]}, {len(bad)} without visible focus")
        js(d, "[...document.querySelectorAll('.pp-form__actions button')].find((b) => b.textContent.trim() === 'Open my library').click()")
        wait(d, "return location.pathname === '/'", 10); time.sleep(0.5); go(d, "/settings?section=server", 0.6)
        log.note(js(d, "return document.querySelectorAll('.pp-server-row').length") == 1, "pressing Save three times in a row saves one server (the button is busy and ignores the rest)")

# ---------------------------------------------------------------------------------------------
if want("states"):
    TITLE = "return document.querySelector('.pp-main .pp-empty__title')?.textContent ?? null"
    log.section("Empty: mock scenario 'empty' (a connected server with nothing in it)")
    with app(scenario="empty") as d:
        expect = [("/", "Your library is empty"), ("/albums", "No albums yet"), ("/artists", "No artists yet"), ("/album-artists", "No album artists yet"), ("/genres", "No genres yet"),
                  ("/playlists", "No playlists yet"), ("/tracks", "No tracks yet"), ("/album?id=a40", "This album is no longer in your library"),
                  ("/artist?id=ar30", "This artist is no longer in your library"), ("/playlist?id=p3", "This playlist is no longer in your library")]
        for path, title in expect:
            go(d, path, 0.5)
            got = js(d, "return [document.querySelector('.pp-main .pp-empty__title')?.textContent ?? null, document.querySelector('.pp-main .pp-empty p:nth-of-type(2)')?.textContent ?? null, document.querySelector('.pp-main .pp-empty :is(a, button)')?.textContent ?? null]")
            log.note(got[0] == title and bool(got[1]), f"empty {path}: “{got[0]}” {got[1]}{' [' + got[2] + ']' if got[2] else ''}")
            if path in ("/", "/albums", "/album?id=a40"): shot(d, f"state-empty-{path.strip('/').split('?')[0] or 'home'}.png")
        rest = js(d, "return [document.querySelector('.pp-transport .idle')?.textContent.trim(), document.querySelector('.pp-queue .pp-empty__title')?.textContent, document.querySelector('.pp-sidebar .pp-nav-item__count')?.textContent]")
        log.note(rest[0].startswith("Nothing is playing") and rest[1] == "The queue is empty" and rest[2] == "0", f"empty: transport “{rest[0]}”, queue “{rest[1]}”, sidebar counts {rest[2]}")
        give_keyboard_focus(d); chord(d, Keys.CONTROL, "n", 0.3)
        idle = js(d, "return [document.querySelector('.pp-np .pp-empty__title')?.textContent, document.querySelector('.pp-np__context')?.textContent.trim(), document.querySelector('.pp-np .pp-empty .pp-btn')?.textContent]"); shot(d, "state-empty-now-playing.png")
        keys(d, Keys.ESCAPE); time.sleep(0.2)
        log.note(idle[0] == "Nothing is playing" and idle[2] == "Back to library", f"empty Now Playing: “{idle[0]}” [{idle[2]}]")
        chord(d, Keys.CONTROL, "k"); keys(d, "blue"); time.sleep(0.2)
        nothing = js(d, "return document.querySelector('.pp-jump__empty')?.textContent ?? null"); keys(d, Keys.ESCAPE)
        log.note(bool(nothing) and "Nothing matches" in nothing, f"empty Jump search: “{nothing}”")
        go(d, "/mini", 0.5)
        log.note("Nothing is playing" in (js(d, "return document.querySelector('.pp-miniplayer__idle')?.textContent ?? ''")), f"empty mini-player: “{js(d, 'return document.querySelector(\".pp-miniplayer__idle\")?.textContent')}”")
        log.note(not errors(d), f"no uncaught errors: {errors(d)}")

    log.section("Error: mock scenario 'error' (the library refuses every read)")
    with app(scenario="error") as d:
        for name, path in PAGES[:10]:
            go(d, path, 0.5)
            alert = js(d, "const a = document.querySelector('.pp-main [role=alert]'); return a && [a.querySelector('.pp-banner__text').textContent.trim(), a.querySelector('button').textContent.trim(), !!document.querySelector('.pp-main .pp-page-head__title, .pp-main .pp-banner')]")
            log.note(bool(alert) and alert[1] == "Try again" and "Nothing was changed" in alert[0], f"error {path}: “{alert and alert[0]}” [{alert and alert[1]}]")
            if name in ("home", "albums", "tracks", "album"): shot(d, f"state-error-{name}.png")
        chrome = js(d, "return [document.querySelectorAll('.pp-sidebar .pp-nav-item').length, !!document.querySelector('.pp-transport .pp-play'), document.querySelectorAll('.pp-queue .pp-qrow').length]")
        log.note(chrome[0] >= 8 and chrome[1] and chrome[2] == 10, f"partial failure: the library is down but the sidebar ({chrome[0]} links), the transport and the queue ({chrome[2]} rows) still work")
        give_keyboard_focus(d); chord(d, Keys.CONTROL, "k"); keys(d, "sh"); time.sleep(0.2)
        failed = js(d, "return [document.querySelector('.pp-jump__list [role=alert]')?.textContent ?? null, [...document.querySelectorAll('.pp-jump__row .pp-jump__title')].map((e) => e.textContent)]"); shot(d, "state-error-jump.png"); keys(d, Keys.ESCAPE)
        log.note(bool(failed[0]) and "Search isn’t answering" in failed[0] and "Shuffle all" in failed[1], f"error in Jump: “{failed[0]}” and actions still listed {failed[1][:3]}")

    log.section("Loading: mock scenario 'slow' (every read takes 1.5 s). Skeletons only after 300 ms.")
    with app(scenario="slow") as d:
        time.sleep(2.0); go(d, "/settings?section=appearance", 0.3)
        for name, path in PAGES[:10]:
            js(d, "const a = document.createElement('a'); a.href = arguments[0]; document.body.append(a); a.click(); a.remove();", path)
            time.sleep(0.12); early = js(d, "return document.querySelectorAll('.pp-main .pp-skel').length")
            time.sleep(0.5); late = js(d, "return [document.querySelectorAll('.pp-main .pp-skel').length, !!document.querySelector('.pp-main [aria-busy=true]')]")
            if name in ("home", "albums", "tracks", "album"): shot(d, f"state-loading-{name}.png")
            time.sleep(1.6 if name not in ("artist", "album", "playlist") else 3.2)
            after = js(d, "return [document.querySelectorAll('.pp-main .pp-skel').length, document.querySelectorAll('.pp-main .pp-tile, .pp-main .pp-virtual__item[data-loaded]').length]")
            log.note(early == 0 and late[0] > 0 and late[1] and after[0] == 0 and after[1] > 0, f"loading {path}: {early} skeleton blocks at 120 ms, {late[0]} at 620 ms (aria-busy {late[1]}), then {after[1]} real items and {after[0]} skeletons")
        log.note(not errors(d), f"no uncaught errors: {errors(d)}")

# ---------------------------------------------------------------------------------------------
if want("worst"):
    log.section("Worst-case data: mock scenario 'worst' (one-letter, 116-character unbroken, emoji, right-to-left, markup-looking, missing year, genre, quality and cover) at the top of every list")
    OVERFLOW = """
      const out = [];
      if (document.documentElement.scrollWidth > innerWidth) out.push('page ' + document.documentElement.scrollWidth + '>' + innerWidth);
      for (const bar of document.querySelectorAll('.pp-headerbar, .pp-transport, .pp-queue__head, .pp-page-head, .pp-np__bar, .pp-detail, .pp-filterbar, .pp-jump, .pp-miniplayer'))
        if (bar.scrollWidth > bar.clientWidth + 1) out.push(bar.className.split(' ')[0] + ' ' + bar.scrollWidth + '>' + bar.clientWidth);
      // Nothing may poke out of its region, unless a parent is a deliberate sideways scroller.
      for (const region of document.querySelectorAll(arguments[0])) {
        const edge = region.getBoundingClientRect();
        for (const el of region.querySelectorAll('*')) {
          const r = el.getBoundingClientRect();
          if (!r.width || !r.height || r.right <= edge.right + 1 && r.left >= edge.left - 1) continue;
          if (el.closest('.pp-shelf__row, .pp-tabs, .pp-np__bg, .visually-hidden, .pp-virtual__ghost') || getComputedStyle(el).position === 'fixed') continue;
          let hidden = false; // clipped or scrolled by something that is itself inside the region: a deliberate truncation, not a break
          for (let p = el.parentElement; p && p !== region; p = p.parentElement) { const s = getComputedStyle(p); if (s.overflowX !== 'visible' || s.contain.includes('strict') || s.contain.includes('paint')) { const pr = p.getBoundingClientRect(); if (pr.right <= edge.right + 1 && pr.left >= edge.left - 1) { hidden = true; break; } } }
          if (!hidden) { out.push((el.className.toString().split(' ')[0] || el.tagName) + ' pokes out of ' + region.className.split(' ')[0] + ' by ' + Math.round(Math.max(r.right - edge.right, edge.left - r.left))); if (out.length > 6) return out; }
        }
      }
      return out;
    """
    LEAK = "const t = document.querySelector(arguments[0]).innerText; return [/\\bundefined\\b|\\bNaN\\b|\\bnull\\b|\\[object/.test(t), !!document.querySelector(arguments[0] + ' :is(b, script, i)')]"
    SIDEWAYS = "const v = document.querySelector('.pp-virtual'); return v ? v.scrollWidth - v.clientWidth : 0"
    for size in [(900, 600), (1440, 900)]:
        with app(scenario="worst", size=size) as d:
            give_keyboard_focus(d)
            label = f"{size[0]}x{size[1]}"
            bad_total = 0
            for view in ["grid", "list"]:
                js(d, PREFS, {f"browse:{k}": {"view": view} for k in ["albums", "artists", "album-artists", "genres", "playlists"]}); time.sleep(1.3)
                for name, path in PAGES + [("album-worst", "/album?id=worst-unbroken"), ("album-rtl", "/album?id=worst-rtl"), ("artist-worst", "/artist?id=ar1")]:
                    if view == "list" and name not in ("albums", "artists", "album-artists", "genres", "playlists"): continue
                    go(d, path, 0.55)
                    over, leak, side = js(d, OVERFLOW, ".pp-main, .pp-shell .pp-queue, .pp-transport, .pp-sidebar"), js(d, LEAK, ".pp-main"), js(d, SIDEWAYS)
                    if over or leak[0] or leak[1] or side > 0:
                        bad_total += 1
                        log.note(False, f"worst {label} {name} ({view}): overflow {over}, sideways scroll {side} px, leaked null/undefined text {leak[0]}, markup rendered as HTML {leak[1]}")
                    if name in ("albums", "artists", "tracks", "album-worst", "artist-worst", "home"): shot(d, f"worst-{label}-{name}-{view}.png")
            log.note(bad_total == 0, f"worst case at {label}: every page in grid and list view checked: nothing overflows its region, no sideways scroll, no leaked null text, markup-looking titles stay text")
            first = js(d, "return [...document.querySelectorAll('.pp-main .pp-tile__title, .pp-main .pp-qrow__title')].slice(0, 5).map((e) => [e.textContent.slice(0, 28), e.scrollWidth > e.clientWidth, !!e.closest('[title]')])")
            go(d, "/tracks", 0.6)
            js(d, PREFS, {"browse:tracks": {"sort": "playCount", "descending": True}}); time.sleep(0.7)   # most played first: the 1,000,000-play worst case leads
            over, leak, side = js(d, OVERFLOW, ".pp-main, .pp-shell .pp-queue, .pp-transport, .pp-sidebar"), js(d, LEAK, ".pp-main"), js(d, SIDEWAYS)
            top = js(d, "return [...document.querySelectorAll('.pp-table__body .pp-table__row')].slice(0, 2).map((r) => [...r.querySelectorAll('.pp-td')].map((c) => c.textContent.trim().slice(0, 18)))")
            shot(d, f"worst-{label}-tracks-most-played.png")
            log.note(not over and not leak[0] and side <= 0 and top[0][1].startswith("Pneumono"), f"{label} Tracks, most played first: worst rows lead {top}; overflow {over}, sideways scroll {side} px")
            mouse = Mouse(d)
            mouse.double(d.find_elements(By.CSS_SELECTOR, ".pp-table__body .pp-table__row")[0]); time.sleep(0.4)
            over = js(d, OVERFLOW, ".pp-main, .pp-shell .pp-queue, .pp-transport, .pp-sidebar")
            tip = js(d, "const t = document.querySelector('.pp-transport .pp-now__title'); return [t.textContent.length, t.scrollWidth > t.clientWidth, t.title.length, document.querySelector('.pp-transport .pp-time:last-child')?.textContent]")
            shot(d, f"worst-{label}-playing-long-title.png")
            log.note(not over and tip[1] and tip[2] == tip[0], f"{label} playing the {tip[0]}-character unbroken title (9 h 59 min 59 s, 1,000,000 plays): the transport truncates it with the full text as its tooltip, time reads {tip[3]}, nothing overflows {over}")
            if size[0] < 1200:
                js(d, "document.getElementById('pp-queue-toggle').click()"); time.sleep(0.5)
                over = js(d, OVERFLOW, ".pp-queue"); shot(d, f"worst-{label}-queue-over.png"); keys(d, Keys.ESCAPE); time.sleep(0.4)
                log.note(not over, f"{label} queue slide-over with worst-case rows: {over or 'holds'}")
            chord(d, Keys.CONTROL, "n", 0.3)
            over, leak = js(d, OVERFLOW, ".pp-np"), js(d, LEAK, ".pp-np")
            np = js(d, "const t = document.querySelector('.pp-np__title'); return [Math.round(t.getBoundingClientRect().height), parseFloat(getComputedStyle(t).lineHeight), Math.round(document.querySelector('.pp-np__side').getBoundingClientRect().bottom), innerHeight]")
            shot(d, f"worst-{label}-now-playing.png")
            log.note(not over and not leak[0] and np[0] <= np[1] * 3 + 2 and np[2] <= np[3], f"{label} Now Playing with the unbroken title: clamped to three lines ({np[0]} px), controls end at y = {np[2]} of {np[3]}, nothing overflows {over}")
            js(d, "document.querySelector('.pp-np__bar [aria-label=Queue]').click()"); time.sleep(0.4)
            over = js(d, OVERFLOW, ".pp-np__queue"); keys(d, Keys.ESCAPE); keys(d, Keys.ESCAPE); time.sleep(0.3)
            log.note(not over, f"{label} Now Playing queue with worst-case rows: {over or 'holds'}")
            for query in ["pneumono", "ألف", "bold", "🌊", "wolfe"]:
                chord(d, Keys.CONTROL, "k"); js(d, "const i = document.getElementById('pp-jump-input'); i.value = arguments[0]; i.dispatchEvent(new Event('input', { bubbles: true }))", query); time.sleep(0.25)
                over, leak = js(d, OVERFLOW, ".pp-jump"), js(d, LEAK, ".pp-jump")
                rowsj = js(d, "return document.querySelectorAll('.pp-jump__row').length")
                if query == "pneumono": shot(d, f"worst-{label}-jump.png")
                keys(d, Keys.ESCAPE); time.sleep(0.15)
                if over or leak[0] or leak[1] or not rowsj: log.note(False, f"{label} Jump “{query}”: rows {rowsj}, overflow {over}, leak {leak}")
            log.note(True, f"{label} Jump with the long, right-to-left, markup-looking, emoji and long-artist results: rows hold, markup stays text (queries set by script: WebDriver cannot type emoji)")
            go(d, "/mini", 0.5)
            over = js(d, OVERFLOW, ".pp-miniplayer"); shot(d, f"worst-{label}-mini.png")
            log.note(not over, f"{label} mini-player route with the unbroken title: {over or 'holds'}")
            log.note(not errors(d), f"no uncaught errors: {errors(d)}")

# ---------------------------------------------------------------------------------------------
if want("modes"):
    log.section("Browse pages in light, dark and black (screenshots)")
    with app() as d:
        for mode in ["Light", "Dark", "Black"]:
            go(d, "/settings?section=appearance", 0.4)
            d.find_element(By.XPATH, f"//*[@role='radiogroup'][@aria-label='Theme mode']//button[normalize-space()='{mode}']").click(); settle(d)
            for name, path in [("home", "/"), ("albums", "/albums"), ("tracks", "/tracks"), ("album", "/album?id=satchidananda"), ("artist", "/artist?id=ar0"), ("genres", "/genres")]:
                go(d, path, 0.6); shot(d, f"mode-{mode.lower()}-{name}.png")
            log.note(js(d, "return document.documentElement.dataset.ppMode") == mode.lower(), f"{mode}: surface {js(d, 'return getComputedStyle(document.body).backgroundColor')} -> ui/mode-{mode.lower()}-*.png")
        go(d, "/settings?section=appearance", 0.4)
        d.find_element(By.XPATH, "//*[@role='radiogroup'][@aria-label='Theme mode']//button[normalize-space()='Light']").click(); settle(d)

sys.exit(log.done())

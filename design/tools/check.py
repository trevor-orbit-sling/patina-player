"""Scripted behaviour and contrast checks for the master UI page (ui-craft S6.4, S5.1).

Run:  uv run --with playwright --with axe-playwright-python python design/tools/check.py
"""
import json
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

HERE = Path(__file__).resolve().parent.parent
URL = f"file://{HERE}/master.html"
fails = []


def check(name, ok, detail=""):
    print(f"{'pass' if ok else 'FAIL'}  {name}{'  ' + str(detail) if detail and not ok else ''}")
    if not ok:
        fails.append(name)


def lum(h):
    c = [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]
    c = [v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4 for v in c]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def ratio(a, b):
    x, y = sorted((lum(a), lum(b)), reverse=True)
    return (x + 0.05) / (y + 0.05)


def contrast_matrix():
    """Every sample scheme x mode, for the role pairs the UI actually puts text on."""
    d = json.loads((HERE / "src/schemes.json").read_text())
    pairs = [("on-surface", "surface", 4.5), ("on-surface", "surface-container-highest", 4.5),
             ("on-surface-variant", "surface", 4.5), ("on-surface-variant", "surface-container-high", 4.5),
             ("on-primary", "primary", 4.5), ("on-secondary-container", "secondary-container", 4.5),
             ("primary", "surface", 3.0), ("primary", "surface-container", 3.0), ("outline", "surface", 3.0),
             ("on-error-container", "error-container", 4.5), ("inverse-on-surface", "inverse-surface", 4.5)]
    worst = {}
    for key, hexes in d["schemes"].items():
        seed, style, ci, mode = key.split("|")
        base = {r: hexes[i * 6:i * 6 + 6] for i, r in enumerate(d["roles"])}
        for m in ([mode] if mode == "light" else ["dark", "black"]):
            s = {**base, **(d["black"] if m == "black" else {})}
            for fg, bg, need in pairs:
                r = ratio(s[fg], s[bg])
                band = "default-and-up" if int(ci) >= 2 else "low"
                k = (fg, bg, need, band)
                if k not in worst or r < worst[k][0]:
                    worst[k] = (r, f"{seed}/{style}/{d['contrasts'][int(ci)]}/{m}")
    print("\nWorst contrast per pair (all 5 seeds x 9 styles x 3 modes)")
    for (fg, bg, need, band), (r, where) in sorted(worst.items()):
        flag = "ok " if r >= need else "LOW"
        print(f"  {flag} {fg} on {bg} [{band}]: {r:.2f}:1 (needs {need}) at {where}")
        if band == "default-and-up":
            check(f"contrast {fg} on {bg} at Default contrast and above", r >= need, f"{r:.2f} at {where}")


def main() -> int:
    with sync_playwright() as p:
        browser = p.chromium.launch()
        page = browser.new_page(viewport={"width": 1440, "height": 900})
        errors = []
        page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
        page.on("pageerror", lambda e: errors.append(str(e)))
        requests = []
        page.on("request", lambda r: requests.append(r.url) if not r.url.startswith(("file:", "data:")) else None)
        page.goto(URL)
        page.wait_for_timeout(300)

        # Skip link is the first tab stop
        page.keyboard.press("Tab")
        check("skip link is first focus", page.evaluate("document.activeElement.className") == "mp-skip")

        # Jump: opens on Ctrl+K, focus stays in the input, arrows move aria-activedescendant, Esc returns focus
        opener = page.locator('[data-win="home"] [data-act="jump"]')
        opener.focus()
        w0 = page.evaluate("document.documentElement.clientWidth")
        page.keyboard.press("Control+k")
        dlg = page.locator("#pp-jump-dialog")
        check("Ctrl+K opens Jump", dlg.evaluate("d => d.open"))
        check("no sideways shift when Jump opens", page.evaluate("document.documentElement.clientWidth") == w0)
        check("focus is in the Jump input", page.evaluate("document.activeElement.getAttribute('role')") == "combobox")
        check("empty query shows recent jumps", dlg.locator(".pp-jump__group").first.inner_text() == "Recent")
        page.keyboard.type("bjork")
        check("diacritic-insensitive: 'bjork' finds Björk", "Björk" in dlg.locator('[aria-selected="true"]').inner_text())
        page.keyboard.press("Control+a"); page.keyboard.type("千")
        check("CJK query finds 千のナイフ", "千のナイフ" in dlg.inner_text())
        page.keyboard.press("Control+a"); page.keyboard.type("la")
        first = page.evaluate("document.activeElement.getAttribute('aria-activedescendant')")
        check("first row highlighted after typing", dlg.locator(f"#{first}").get_attribute("aria-selected") == "true")
        page.keyboard.press("ArrowDown")
        second = page.evaluate("document.activeElement.getAttribute('aria-activedescendant')")
        check("ArrowDown moves the highlight, not focus", second != first and page.evaluate("document.activeElement.tagName") == "INPUT")
        g0 = dlg.locator(f"#{second}").get_attribute("data-group")
        page.keyboard.press("Tab")
        third = page.evaluate("document.activeElement.getAttribute('aria-activedescendant')")
        check("Tab jumps to the next group", dlg.locator(f"#{third}").get_attribute("data-group") != g0)
        page.keyboard.press("Control+a"); page.keyboard.type("zzzz")
        check("no-match state", "Nothing matches" in dlg.inner_text())
        page.keyboard.press("Escape")
        check("Esc closes Jump", not dlg.evaluate("d => d.open"))
        check("focus returns to the opener", page.evaluate("document.activeElement.dataset.act") == "jump")
        page.keyboard.press("Control+k"); page.keyboard.type("blue"); page.keyboard.press("Shift+Enter")
        check("Shift+Enter plays the hit and closes", not dlg.evaluate("d => d.open") and "Playing Blue" in page.locator("#pp-toaster").inner_text())

        # Right-click menu
        row = page.locator('[data-win="tracks"] .pp-table__body .pp-table__row').nth(6)
        row.scroll_into_view_if_needed(); row.focus(); row.click(button="right", position={"x": 80, "y": 12})
        menu = page.locator("#pp-menu")
        check("right-click opens the menu", menu.evaluate("m => m.matches(':popover-open')"))
        check("first menu item focused", page.evaluate("document.activeElement.textContent").startswith("Play now"))
        page.keyboard.press("ArrowDown"); page.keyboard.press("ArrowDown"); page.keyboard.press("ArrowDown")
        check("arrows skip the separator", page.evaluate("document.activeElement.textContent").startswith("Add to playlist"))
        page.keyboard.press("End"); page.keyboard.press("ArrowDown")
        check("menu loops", page.evaluate("document.activeElement.textContent").startswith("Play now"))
        page.keyboard.press("t")
        check("typeahead", page.evaluate("document.activeElement.textContent").startswith("Track details"))
        page.keyboard.press("Escape")
        check("Esc closes the menu", not menu.evaluate("m => m.matches(':popover-open')"))
        check("focus returns to the row", page.evaluate("document.activeElement.classList.contains('pp-table__row')"))
        page.keyboard.press("ArrowDown")
        check("arrow keys move between rows", page.evaluate("document.activeElement.getAttribute('aria-rowindex')") == "9")

        # Theming contract: tokens swap, nothing else
        before = page.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary')")
        page.locator('.mp-bar [data-val="warm"]').click(); page.wait_for_timeout(500)
        warm = page.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary')")
        check("cover source changes the primary role", before != warm, f"{before} {warm}")
        title0 = page.locator('[data-win="home"] [data-np="title"]').inner_text()
        page.locator('[data-win="home"] [data-act="next"]').click(); page.wait_for_timeout(500)
        nxt = page.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary')")
        check("Next changes the track", page.locator('[data-win="home"] [data-np="title"]').inner_text() != title0)
        check("theme follows the new cover", nxt != warm, f"{warm} {nxt}")
        page.locator('.mp-bar [data-val="black"]').click(); page.wait_for_timeout(500)
        check("black mode: surface is pure black", page.evaluate("getComputedStyle(document.querySelector('[data-win=home]')).backgroundColor") == "rgb(0, 0, 0)")
        page.locator('[data-win="settings"] [data-set="contrast"][data-val="4"]').click()
        check("settings chip is checked and URL records it", page.locator('[data-win="settings"] [data-set="contrast"][data-val="4"]').get_attribute("aria-checked") == "true" and "contrast=4" in page.url)
        page.locator('[data-win="settings"] [data-set="style"][data-val="TonalSpot"]').focus(); page.keyboard.press("ArrowRight")
        check("arrow keys move within a chip row", "style=Neutral" in page.url)
        page.reload(); page.wait_for_timeout(300)
        check("reload keeps the scheme", "mode=black" in page.url and page.evaluate("document.documentElement.dataset.ppMode") == "black")

        # Waveform slider
        wave = page.locator('[data-win="home"] [data-wave]')
        wave.focus(); v0 = wave.get_attribute("aria-valuetext"); page.keyboard.press("ArrowRight")
        check("waveform is a keyboard slider with a time label", wave.get_attribute("aria-valuetext") != v0 and " of " in v0, v0)
        toggle = page.locator('[data-win="home"] [data-act="toggle"]')
        if toggle.get_attribute("aria-label") == "Play":
            toggle.click()
        wave.scroll_into_view_if_needed()
        box = wave.bounding_box()
        y = box["y"] + box["height"] / 2
        page.mouse.move(box["x"] + box["width"] * .3, y)
        page.mouse.down()
        page.mouse.move(box["x"] + box["width"] * .8, y)
        page.wait_for_timeout(1100)  # Cross a playback update with the pointer held.
        preview = wave.evaluate("e => Number(e.style.getPropertyValue('--pp-progress'))")
        check("scrub preview survives a playback update", abs(preview - .8) < .02
              and int(wave.get_attribute("aria-valuenow")) < 75 and wave.locator(".pp-wave__time").is_visible())
        page.mouse.up()
        check("release commits the preview", abs(int(wave.get_attribute("aria-valuenow")) - 80) < 2)

        # Queue panel toggle, wide (docked) and narrow (slides over)
        q = page.locator('[data-win="home"] [data-act="queue"]'); q.click()
        check("queue toggle closes the docked panel", page.locator('[data-win="home"] .pp-queue').is_hidden())
        page.set_viewport_size({"width": 1000, "height": 700}); page.wait_for_timeout(200)
        check("queue collapses below 1200 px", page.locator('[data-win="albums"] .pp-queue').evaluate("e => getComputedStyle(e).visibility") == "hidden")
        check("no sideways scroll at 1000 px", page.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth") <= 1)
        page.set_viewport_size({"width": 900, "height": 600}); page.wait_for_timeout(200)
        check("no sideways scroll at 900 px (minimum window)", page.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth") <= 1)

        # Reduced motion: colour change is instant
        rm = browser.new_page(reduced_motion="reduce"); rm.goto(URL); rm.locator('.mp-bar [data-val="light"]').click()
        check("reduced motion: no colour transition", rm.evaluate("document.documentElement.style.transition") == "none")
        rm.close()

        check("no console errors", not errors, errors[:3])
        check("no network requests", not requests, requests[:3])

        # axe
        try:
            from axe_playwright_python.sync_playwright import Axe
            for mode in ("light", "dark", "black"):
                ax = browser.new_page(viewport={"width": 1440, "height": 900}); ax.goto(f"{URL}?mode={mode}&colour=verdigris"); ax.wait_for_timeout(300)
                res = Axe().run(ax).response
                v = [(x["id"], x["impact"], len(x["nodes"]), x["nodes"][0]["target"]) for x in res["violations"]]
                check(f"axe ({mode}): no violations", not v, v)
                ax.close()
        except ImportError:
            print("skip  axe (axe-playwright-python not available)")
        browser.close()
    contrast_matrix()
    print(f"\n{len(fails)} failing" if fails else "\nall checks pass")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())

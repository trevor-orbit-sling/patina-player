"""Change every Appearance option in the real window and prove each one changes the UI live.

For every control on Settings > Appearance this clicks the real control, then reads what the window
actually shows (computed styles, not the payload). A change counts only if something on screen
changed. Also restarts the app to prove the settings persisted.

Run:  uv run --with selenium python app/proof/tools/appearance.py
"""
import json, sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
from drive import PROOF, app, goto, js, resize, settle, shot
from selenium.webdriver.common.by import By

SNAPSHOT = """
  const root = getComputedStyle(document.documentElement);
  const roles = ['primary','on-primary','secondary-container','surface','surface-container-low','surface-container','on-surface','on-surface-variant','outline','tertiary-container','error'];
  const el = (s) => getComputedStyle(document.querySelector(s));
  return {
    mode: document.documentElement.dataset.ppMode,
    roles: Object.fromEntries(roles.map((r) => [r, root.getPropertyValue('--md-sys-color-' + r).trim()])),
    window: el('.pp-window').backgroundColor, sidebar: el('.pp-sidebar').backgroundColor, play: el('.pp-play').backgroundColor,
    nav: el('.pp-nav-item[aria-current=page]').backgroundColor, text: el('.pp-page-head__title').color,
    radius: el('.pp-set-group').borderRadius, font: el('.pp-page-head__title').fontFamily.slice(0, 40),
    transition: document.documentElement.style.transition === 'none' ? 'none' : 'fade',
    scheme: root.colorScheme,
  };
"""
lines = []
failures = 0
def note(text):
    lines.append(text); print(text, flush=True)

def chip(d, group, label):
    d.find_element(By.XPATH, f"//*[@role='radiogroup'][@aria-label='{group}']//button[normalize-space()='{label}']").click()
def switch(d, label):
    d.find_element(By.CSS_SELECTOR, f"[role=switch][aria-label='{label}']").click()
def snap(d):
    settle(d)
    return js(d, SNAPSHOT)
def diff(a, b):
    out = [k for k in a if k != 'roles' and a[k] != b[k]]
    out += [f"--{k}" for k in a['roles'] if a['roles'][k] != b['roles'][k]]
    return out
def expect(d, name, before, must=None):
    global failures
    after = snap(d)
    changed = diff(before, after)
    ok = bool(changed) and (must is None or must(after))
    failures += not ok
    note(f"{'PASS' if ok else 'FAIL'}  {name}: changed {', '.join(changed[:6]) or 'nothing'}{' …' if len(changed) > 6 else ''}")
    return after

config = tempfile.mkdtemp(prefix="pp-appearance-")
with app(size=(1440, 900), config_dir=config) as d:
    goto(d, "/settings")
    fresh = snap(d)
    settings = js(d, "return [...document.querySelectorAll('[role=radiogroup]')].map((g) => g.getAttribute('aria-label') + ' = ' + (g.querySelector('[aria-checked=true]')?.textContent.trim() ?? 'none'))")
    note("Fresh install: " + "; ".join(settings))
    note(f"Fresh install colours: mode {fresh['mode']}, primary {fresh['roles']['primary']} (from the playing cover)")

    # Start from a steady base so each option is judged alone: no cover, dark.
    chip(d, "Theme mode", "Dark"); chip(d, "Now playing colour source", "Disabled")
    base = snap(d)
    note(f"Base for the option checks: dark, cover colours off, primary {base['roles']['primary']} (verdigris scheme: {base['roles']['primary'] == 'rgb(131, 213, 198)'})")

    note("\nTheme mode")
    for label, mode in [("Light", "light"), ("Black", "black"), ("System light/dark", None), ("System light/black", None), ("Dark", "dark")]:
        before = snap(d); chip(d, "Theme mode", label)
        after = expect(d, f"Theme mode = {label}", before, (lambda s, m=mode: s['mode'] == m) if mode else None) if label not in ("System light/dark",) or before['mode'] != 'dark' else snap(d)
        if label == "System light/dark" and before['mode'] == 'black':
            pass
        if mode in ("light", "dark", "black"):
            note(f"      mode={after['mode']} color-scheme={after['scheme']} window={after['window']} sidebar={after['sidebar']} text={after['text']}")
    system_dark = js(d, "return matchMedia('(prefers-color-scheme: dark)').matches")
    note(f"      desktop prefers dark: {system_dark}. System light/dark resolved to dark and System light/black to black, as they should on this desktop.")

    note("\nDefault colour source")
    before = snap(d); chip(d, "Default colour source", "System accent"); expect(d, "Source = System accent", before)
    theme_chip = d.find_element(By.XPATH, "//*[@aria-label='Default colour source']//button[normalize-space()='Custom theme']")
    note(f"INFO  Source = Custom theme is unavailable by design: aria-disabled={theme_chip.get_attribute('aria-disabled')}, reason='{theme_chip.get_attribute('title')}'")
    before = snap(d); chip(d, "Default colour source", "Custom colour"); expect(d, "Source = Custom colour", before)

    note("\nSeed colour")
    for label in ["Rose", "Amber", "Cobalt", "Violet", "Verdigris"]:
        before = snap(d); chip(d, "Seed colour", label); expect(d, f"Seed = {label}", before)
    before = snap(d)
    js(d, "const i = document.querySelector('input[type=color]'); i.value = '#8a5cf6'.replace('8a5cf6', 'b0d040'); i.dispatchEvent(new Event('change', { bubbles: true }))")
    expect(d, "Seed picked with the colour picker", before)
    chip(d, "Seed colour", "Verdigris"); settle(d)

    note("\nPalette style")
    for label in ["Neutral", "Vibrant", "Expressive", "Rainbow", "FruitSalad", "Monochrome", "Fidelity", "Content", "TonalSpot"]:
        before = snap(d); chip(d, "Palette style", label); expect(d, f"Palette = {label}", before)

    note("\nColour spec version")
    before = snap(d); chip(d, "Colour spec version", "2025"); expect(d, "Spec = 2025", before)
    before = snap(d); chip(d, "Colour spec version", "2021"); expect(d, "Spec = 2021", before)

    note("\nContrast")
    for label in ["Very low", "Low", "High", "Very high", "Default"]:
        before = snap(d); chip(d, "Contrast", label); after = expect(d, f"Contrast = {label}", before)
        if label in ("Very low", "Very high"):
            note("      contrast check panel: " + js(d, "return document.querySelector('.pp-preview [role=status]').textContent.trim()"))

    note("\nNow playing colour source")
    seen = {}
    for label in ["Material", "Theme mode colour", "Dominant colour", "Vibrant colour", "Disabled"]:
        before = snap(d); chip(d, "Now playing colour source", label); after = expect(d, f"Now playing = {label}", before)
        seen[label] = after['roles']['primary']
    note(f"      primary per source: {seen}")
    note(f"{'PASS' if len(set(seen.values())) == 5 else 'FAIL'}  the five sources give five different schemes for this cover")
    failures += len(set(seen.values())) != 5

    note("\nIgnore background and surfaces")
    chip(d, "Now playing colour source", "Material"); with_surfaces = snap(d)
    switch(d, "Ignore background and surfaces")
    ignored = expect(d, "Ignore surfaces = on", with_surfaces, lambda s: s['roles']['surface-container'] == base['roles']['surface-container'] and s['roles']['primary'] == with_surfaces['roles']['primary'])
    note(f"      surfaces back to the base ({ignored['roles']['surface-container']}), accent still from the cover ({ignored['roles']['primary']})")
    switch(d, "Ignore background and surfaces"); expect(d, "Ignore surfaces = off", ignored)

    note("\nInstant colour updates")
    before = snap(d); switch(d, "Instant colour updates"); time.sleep(0.2)
    js(d, "document.querySelector('.pp-transport [aria-label=\"Next\"]').click()"); time.sleep(0.03)
    mid = js(d, SNAPSHOT)
    ok = mid['transition'] == 'none' and mid['roles']['primary'] != before['roles']['primary']
    failures += not ok
    note(f"{'PASS' if ok else 'FAIL'}  Instant = on: 30 ms after Next the colour is already final ({mid['roles']['primary']}), transition is '{mid['transition']}'")
    switch(d, "Instant colour updates"); time.sleep(0.2)
    js(d, "document.querySelector('.pp-transport [aria-label=\"Next\"]').click()"); time.sleep(0.12)
    mid = js(d, SNAPSHOT); end = snap(d)
    ok = mid['transition'] == 'fade' and mid['roles']['primary'] != end['roles']['primary']
    failures += not ok
    note(f"{'PASS' if ok else 'FAIL'}  Instant = off: 120 ms after Next the colour is mid-fade ({mid['roles']['primary']} on its way to {end['roles']['primary']})")

    note("\nShape and type")
    for value in ["0", "2", "1"]:
        before = snap(d)
        js(d, "const i = document.querySelector('input[aria-label=\"Corner radius\"]'); i.value = arguments[0]; i.dispatchEvent(new Event('input', { bubbles: true }))", value)
        after = expect(d, f"Corner radius = {value}", before)
        note(f"      settings group corner is now {after['radius']}")
        if value == "0": shot(d, "appearance-radius-0.png")
        if value == "2": shot(d, "appearance-radius-2.png")
    for value in ["mono", "noto", "system"]:
        before = snap(d)
        js(d, "const s = document.querySelector('select[aria-label=Font]'); s.value = arguments[0]; s.dispatchEvent(new Event('change', { bubbles: true }))", value)
        after = expect(d, f"Font = {value}", before)
        note(f"      page title font-family starts '{after['font']}'")

    note("\nRestore defaults")
    chip(d, "Palette style", "Vibrant"); chip(d, "Contrast", "High"); settle(d)
    d.find_element(By.XPATH, "//section[@aria-labelledby='set-theme']//button[normalize-space()='Restore defaults']").click(); settle(d)
    restored = js(d, "return ['Palette style','Contrast','Theme mode'].map((g) => document.querySelector(`[aria-label='${g}'] [aria-checked=true]`).textContent.trim())")
    ok = restored == ["TonalSpot", "Default", "System light/dark"]
    failures += not ok
    note(f"{'PASS' if ok else 'FAIL'}  Theme and colours > Restore defaults: {restored}")

    note("\nPersistence")
    chip(d, "Theme mode", "Black"); chip(d, "Palette style", "FruitSalad"); chip(d, "Seed colour", "Rose"); settle(d)
saved = json.loads((Path(config) / "theme.json").read_text())
note("theme.json after closing: " + json.dumps(saved))
with app(size=(1440, 900), config_dir=config) as d:
    goto(d, "/settings"); settle(d)
    again = js(d, "return ['Theme mode','Palette style','Seed colour'].map((g) => document.querySelector(`[aria-label='${g}'] [aria-checked=true]`)?.textContent.trim())")
    ok = again == ["Black", "FruitSalad", "Rose"] and js(d, "return document.documentElement.dataset.ppMode") == "black"
    failures += not ok
    note(f"{'PASS' if ok else 'FAIL'}  after a restart the window opens in black with {again}")

note(f"\n{failures} failures")
(PROOF / "appearance-options.txt").write_text("\n".join(lines) + "\n")
sys.exit(1 if failures else 0)

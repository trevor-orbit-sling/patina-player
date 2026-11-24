"""Prove the five WebKitGTK unknowns from DESIGN.md in the real Tauri window, on the app's own UI.

Each check exercises the feature where the app uses it, not a toy probe:
  1. color-mix()            state layers, scrims and shadows in tokens.css
  2. @property transitions  the 320 ms colour cross-fade on :root
  3. popover                the right-click menu
  4. container queries      queue slide-over and transport folding below 1200 / 1100 px
  5. SVG mask               the waveform

Run:  uv run --with selenium --with pillow python app/proof/tools/webkit_unknowns.py
"""
import sys, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
from drive import PROOF, app, click, js, resize, role, settle, shot
from PIL import Image
from selenium.webdriver.common.action_chains import ActionChains
from selenium.webdriver.common.by import By
from selenium.webdriver.common.keys import Keys

results = []
def check(name, ok, detail):
    results.append((name, ok, detail))
    print(f"{'PASS' if ok else 'FAIL'}  {name}: {detail}", flush=True)

with app(size=(1280, 800)) as d:
    ua = js(d, "return navigator.userAgent")
    print("engine:", ua, flush=True)

    # 1. color-mix -------------------------------------------------------------------------
    supports = js(d, "return CSS.supports('color', 'color-mix(in oklab, red 8%, transparent)')")
    hover = js(d, "return getComputedStyle(document.documentElement).getPropertyValue('--pp-state-hover').trim()")
    ActionChains(d).move_to_element(d.find_element(By.CSS_SELECTOR, ".pp-sidebar a[href='/genres']")).perform()
    time.sleep(0.15)
    painted = js(d, "return getComputedStyle(document.querySelector(\".pp-sidebar a[href='/genres']\")).backgroundColor")
    rest = js(d, "return getComputedStyle(document.querySelector(\".pp-sidebar a[href='/tracks']\")).backgroundColor")
    check("color-mix", bool(supports) and painted != rest and painted not in ("", "rgba(0, 0, 0, 0)"),
          f"CSS.supports={supports}; --pp-state-hover='{hover}'; hovered nav item paints {painted}, resting {rest}")

    # 2. @property transition ---------------------------------------------------------------
    registered = js(d, "return typeof CSS.registerProperty === 'function'")
    before = role(d, "primary")
    samples = d.execute_async_script("""
      const done = arguments[arguments.length - 1];
      const read = () => getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary').trim();
      const bg = () => getComputedStyle(document.querySelector('.pp-play')).backgroundColor;
      const out = [];
      document.querySelector('.pp-transport [aria-label="Next"]').click();
      const t0 = performance.now();
      const tick = () => { out.push([Math.round(performance.now() - t0), read(), bg()]); if (performance.now() - t0 < 520) requestAnimationFrame(tick); else done(out); };
      requestAnimationFrame(tick);
    """)
    after = samples[-1][1]
    distinct = []
    for _, value, _ in samples:
        if value not in distinct:
            distinct.append(value)
    between = [v for v in distinct if v not in (before, after)]
    button_between = len({s[2] for s in samples}) > 2
    check("@property transition", registered and before != after and len(between) >= 5 and button_between,
          f"--md-sys-color-primary went {before} -> {after} through {len(between)} in-between values over {len(samples)} frames "
          f"(e.g. {between[len(between)//2] if between else 'none'} at ~{samples[len(samples)//3][0]} ms); the play button's background faded with it: {button_between}")
    frames = [b[0] - a[0] for a, b in zip(samples, samples[1:])]
    print(f"      frame gaps during the fade: max {max(frames)} ms, mean {sum(frames)/len(frames):.1f} ms over {len(frames)} frames", flush=True)

    # 3. popover ----------------------------------------------------------------------------
    has = js(d, "return typeof HTMLElement.prototype.showPopover === 'function'")
    row = d.find_element(By.CSS_SELECTOR, ".pp-queue .pp-qrow:not(.is-current)")
    row.click()
    ActionChains(d).context_click(row).perform()
    time.sleep(0.25)
    opened = js(d, "const m = document.querySelector('.pp-menu'); return [m.matches(':popover-open'), m.getBoundingClientRect().width > 100, document.activeElement?.textContent.trim(), getComputedStyle(m).boxShadow !== 'none']")
    shot(d, "webkit-popover-menu.png")
    ActionChains(d).send_keys(Keys.ARROW_DOWN).perform()
    second = js(d, "return document.activeElement?.textContent.trim()")
    ActionChains(d).send_keys(Keys.ESCAPE).perform()
    time.sleep(0.15)
    closed = js(d, "return [!document.querySelector('.pp-menu').matches(':popover-open'), document.activeElement?.classList.contains('pp-qrow')]")
    check("popover", has and opened[0] and opened[1] and closed[0] and closed[1],
          f"showPopover exists={has}; right-click opened it in the top layer={opened[0]}, focus on '{opened[2]}', Down moved to '{second}', "
          f"floating shadow (color-mix) drawn={opened[3]}; Esc closed it={closed[0]} and focus returned to the row={closed[1]}")

    # 4. container queries ------------------------------------------------------------------
    wide = js(d, "return [getComputedStyle(document.querySelector('.pp-queue')).position, getComputedStyle(document.querySelector('.pp-transport [aria-label=\"Shuffle\"]')).display]")
    resize(d, 1000, 700)
    narrow = js(d, "return [innerWidth, getComputedStyle(document.querySelector('.pp-queue')).position, getComputedStyle(document.querySelector('.pp-queue')).visibility, getComputedStyle(document.querySelector('.pp-transport [aria-label=\"Shuffle\"]')).display]")
    click(d, ".pp-headerbar [aria-label='Queue']"); time.sleep(0.4)
    over = js(d, "const q = document.querySelector('.pp-queue'); return [getComputedStyle(q).visibility, Math.round(q.getBoundingClientRect().right), innerWidth]")
    shot(d, "webkit-container-queue-over-1000.png")
    click(d, ".pp-queue [aria-label='Hide queue']")
    resize(d, 1280, 800)
    check("container queries", wide[0] == "static" and wide[1] != "none" and narrow[1] == "absolute" and narrow[2] == "hidden" and narrow[3] == "none" and over[0] == "visible" and over[1] == over[2],
          f"at 1280 px the queue is docked ({wide[0]}) and Shuffle shows ({wide[1]}); at {narrow[0]} px the queue is {narrow[1]} and {narrow[2]}, "
          f"Shuffle is display:{narrow[3]}; toggled, it slides over to the right edge ({over[1]} of {over[2]} px, {over[0]})")

    # 5. SVG mask ---------------------------------------------------------------------------
    settle(d)
    mask = js(d, "const s = getComputedStyle(document.querySelector('.pp-transport .pp-wave__bars')); return (s.maskImage || s.webkitMaskImage || '').slice(0, 40)")
    box = js(d, "const r = document.querySelector('.pp-transport .pp-wave').getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom]")
    full = shot(d, "webkit-wave-mask.png")
    strip = Image.open(full).convert("RGB").crop(tuple(int(v) for v in box))
    mid = strip.height // 2
    row_px = [strip.getpixel((x, mid)) for x in range(strip.width)]
    background = strip.getpixel((1, 1))
    changes = sum(1 for a, b in zip(row_px, row_px[1:]) if (sum(abs(p - q) for p, q in zip(a, background)) > 40) != (sum(abs(p - q) for p, q in zip(b, background)) > 40))
    check("SVG mask", mask.startswith("url(") and changes > strip.width // 4,
          f"mask-image is '{mask}...'; along the middle of the {strip.width} px waveform the pixels switch between bar and gap {changes} times (a missing mask would be 0)")

log = PROOF / "webkit-unknowns.txt"
log.write_text(f"WebKitGTK unknowns, real Tauri window\nengine: {ua}\n\n" + "\n".join(f"{'PASS' if ok else 'FAIL'}  {name}: {detail}" for name, ok, detail in results) + "\n")
sys.exit(0 if all(ok for _, ok, _ in results) else 1)

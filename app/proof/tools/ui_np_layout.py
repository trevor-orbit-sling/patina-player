"""Now Playing's composition in the real window (plan section 5), mock data, private headless session.

Run:  app/proof/tools/headless.sh uv run --with selenium python app/proof/tools/ui_np_layout.py
Sizes: 1000x700, 1440x900, 1744x921 (Trevor's window) and 2560x1080 when the virtual monitor allows
(PP_HEADLESS_SIZE=2600x1200). Asserts equal outer margins (within 8 px), the info column filling the
cover's height, and the context line on the window's centre.
"""
import os
import sys
import time

from ui_common import Log, app, errors, js, resize, shot, wait

SIZES = [(1000, 700), (1440, 900), (1744, 921), (2560, 1080)]
MEASURE = """
const box = (s) => { const e = document.querySelector(s); if (!e) return null; const r = e.getBoundingClientRect(); return {l: Math.round(r.left), t: Math.round(r.top), r: Math.round(r.right), b: Math.round(r.bottom), w: Math.round(r.width), h: Math.round(r.height)}; };
const kids = [...document.querySelectorAll('.pp-np__side > *')].map((e) => e.getBoundingClientRect()).filter((r) => r.height > 0);
return { group: box('.pp-np__group'), cover: box('.pp-np__cover'), side: box('.pp-np__side'), context: box('.pp-np__context'),
  first: Math.round(kids[0].top), last: Math.round(kids[kids.length - 1].bottom), wide: matchMedia('(min-width: 1100px)').matches };
"""


def main():
    log = Log("np-layout.txt", "Now Playing composition, real window, mock data")
    limit = tuple(map(int, os.environ.get("PP_HEADLESS_SIZE", "1920x1200").split("x")))
    with app(size=(1440, 900)) as d:
        for mode in ("dark", "light", "black"):
            js(d, "document.querySelector('.pp-np [aria-label=\"Back to library\"]')?.click()")
            applied = d.execute_async_script("const done = arguments[arguments.length - 1], I = window.__TAURI_INTERNALS__; I.invoke('theme_get', {systemDark: true}).then((p) => I.invoke('theme_set', {settings: {...p.settings, mode: arguments[0]}})).then(() => setTimeout(() => done(document.documentElement.dataset.ppMode), 400), (e) => done('error: ' + e))", mode)
            log.note(applied == mode, f"theme mode {applied}")
            for w, h in SIZES:
                if w > limit[0] or h > limit[1]:
                    log.note(None, f"{w}x{h} skipped: the virtual monitor is {limit[0]}x{limit[1]}")
                    continue
                js(d, "document.querySelector('.pp-np [aria-label=\"Back to library\"]')?.click()")
                resize(d, w, h)
                js(d, "document.querySelector('.pp-transport__open').click()")
                wait(d, "return !!document.querySelector('.pp-np__side')", 5)
                time.sleep(0.6)
                m = js(d, MEASURE)
                g, c, s = m["group"], m["cover"], m["side"]
                left, right = g["l"], w - g["r"]
                ok = abs(left - right) <= 8 and abs((m["context"]["l"] + m["context"]["r"]) / 2 - w / 2) <= 8 and s["b"] <= h
                if m["wide"]:
                    ok = ok and abs(m["first"] - c["t"]) <= 2 and abs(m["last"] - c["b"]) <= 2 and c["w"] == c["h"]
                name = shot(d, f"np-layout-{mode}-{w}x{h}.png").name
                log.note(ok, f"{mode} {w}x{h}: outer margins {left}/{right} px, cover {c['w']}x{c['h']}, info {s['w']} px wide from {m['first']} to {m['last']} (cover {c['t']} to {c['b']}), {name}")
        log.note(not errors(d), f"no page errors: {errors(d)}")
    return log.done()


if __name__ == "__main__":
    sys.exit(main())

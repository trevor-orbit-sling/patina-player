"""Now Playing in the UI dev server with mock data (`just ui`, ?mock): screenshots at the plan's
window sizes and the measurements the plan asks for. Headless Chromium with a throwaway profile;
the real-window proof is ui_now_playing.py.

Run:  uv run --with playwright python app/proof/tools/np_mock_shots.py [--base http://localhost:1420] [--modes light,dark,black] [--lyrics split|immersive]
"""
import argparse
import json
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

OUT = Path(__file__).resolve().parents[1] / "ui"
SIZES = [(1000, 700), (1440, 900), (1744, 921), (2560, 1080)]
MEASURE = """() => {
  const box = (s) => { const e = document.querySelector(s); if (!e) return null; const r = e.getBoundingClientRect(); return {l: Math.round(r.left), t: Math.round(r.top), r: Math.round(r.right), b: Math.round(r.bottom), w: Math.round(r.width), h: Math.round(r.height)}; };
  const side = document.querySelector('.pp-np__side');
  const kids = side ? [...side.querySelectorAll(':scope > *')].filter((e) => e.getBoundingClientRect().height > 0).map((e) => e.getBoundingClientRect()) : [];
  return { win: [innerWidth, innerHeight], group: box('.pp-np__group'), cover: box('.pp-np__cover, .pp-np__art .pp-cover'), side: box('.pp-np__side'),
    context: box('.pp-np__context'), first: kids.length ? Math.round(kids[0].top) : null, last: kids.length ? Math.round(kids[kids.length - 1].bottom) : null,
    overflowX: document.documentElement.scrollWidth > innerWidth };
}"""


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", default="http://localhost:1420")
    ap.add_argument("--modes", default="dark")
    ap.add_argument("--sizes", default="")
    ap.add_argument("--tag", default="np")
    ap.add_argument("--js", default="", help="extra script to run after Now Playing opens")
    args = ap.parse_args()
    OUT.mkdir(exist_ok=True)
    sizes = [tuple(map(int, s.split("x"))) for s in args.sizes.split(",")] if args.sizes else SIZES
    failures = 0
    with sync_playwright() as p:
        browser = p.chromium.launch()
        for mode in args.modes.split(","):
            for w, h in sizes:
                page = browser.new_page(viewport={"width": w, "height": h})
                errors = []
                page.on("pageerror", lambda exc: errors.append(str(exc)))
                page.goto(f"{args.base}/?mock")
                page.wait_for_selector(".pp-transport__open")
                page.evaluate("(mode) => document.documentElement.dataset.ppMode !== mode && window.__ppSetMode?.(mode)", mode)
                page.click(".pp-transport__open")
                page.wait_for_selector(".pp-np__side")
                if args.js:
                    page.evaluate(args.js)
                page.wait_for_timeout(700)
                m = page.evaluate(MEASURE)
                name = OUT / f"{args.tag}-{mode}-{w}x{h}.png"
                page.screenshot(path=str(name))
                g = m["group"]
                left, right = g["l"], w - g["r"]
                ok = abs(left - right) <= 8 and not m["overflowX"] and not errors
                failures += not ok
                print(f"{'PASS' if ok else 'FAIL'} {mode} {w}x{h}: margins {left}/{right}, cover {m['cover']['w']}x{m['cover']['h']} at top {m['cover']['t']} bottom {m['cover']['b']}, "
                      f"info {m['side']['w']}x{m['side']['h']} content {m['first']}..{m['last']}, context centre {round((m['context']['l'] + m['context']['r']) / 2)} of {w / 2:.0f}, errors {errors} -> {name.name}")
                page.close()
        browser.close()
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())

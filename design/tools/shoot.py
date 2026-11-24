"""Proof screenshots for the master UI page at exact window sizes, in headless Chromium with a
throwaway profile. ui-craft's shoot.py pins the viewport height to 900 and truncates long file://
names, so this covers the 1000x700 size and the mode x colour matrix; shoot.py still runs the
full-page health check (see DESIGN.md, Proof).

Run:  uv run --with playwright python design/tools/shoot.py [--only home,jump] [--quick]
"""
import argparse
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

HERE = Path(__file__).resolve().parent.parent
SECTIONS = ["home", "albums", "tracks", "jump", "nowplaying", "transport", "settings", "components", "tokens"]
SCHEMES = [("light", "verdigris"), ("dark", "verdigris"), ("black", "verdigris"), ("dark", "warm"), ("light", "cool"), ("black", "cool"), ("dark", "rose")]
SIZES = [(1440, 900), (1000, 700)]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default=",".join(SECTIONS))
    ap.add_argument("--schemes", default="")
    ap.add_argument("--out", default=str(HERE / "proof"))
    args = ap.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    schemes = [tuple(s.split("-")) for s in args.schemes.split(",")] if args.schemes else SCHEMES
    problems = 0
    with sync_playwright() as p:
        browser = p.chromium.launch()
        for w, h in SIZES:
            ctx = browser.new_context(viewport={"width": w, "height": h})
            for mode, colour in schemes:
                for section in args.only.split(","):
                    page = ctx.new_page()
                    errors = []
                    page.on("console", lambda m, e=errors: e.append(m.text) if m.type == "error" else None)
                    page.on("pageerror", lambda exc, e=errors: e.append(str(exc)))
                    page.on("request", lambda r, e=errors: e.append(f"network request: {r.url}") if not r.url.startswith(("file:", "data:")) else None)
                    page.goto(f"file://{HERE}/master.html?only={section}&mode={mode}&colour={colour}")
                    page.wait_for_timeout(250)
                    overflow = page.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth")
                    full = section in ("settings", "components", "tokens")
                    name = f"{section}-{mode}-{colour}-{w}x{h}.png"
                    page.screenshot(path=str(out / name), full_page=full)
                    bad = errors or overflow > 1
                    problems += bool(bad)
                    print(f"{'FAIL' if bad else 'ok  '} {name}" + (f"  overflow {overflow}px" if overflow > 1 else "") + "".join(f"\n     {e}" for e in errors[:4]))
                    page.close()
            ctx.close()
        browser.close()
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())

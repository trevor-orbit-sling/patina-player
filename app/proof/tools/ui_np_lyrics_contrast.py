"""Immersive lyrics over real pixels (plan section 3): contrast of the lyric lines against the
blurred, scrimmed cover, measured from screenshots of the real window in light, dark and black, for
every sample cover that has synced lyrics in the mock. Also the layout facts for Split and Immersive.

Run:  app/proof/tools/headless.sh uv run --with selenium --with pillow python app/proof/tools/ui_np_lyrics_contrast.py
"""
import io
import sys
import time

from PIL import Image

from ui_common import Log, app, errors, js, keys, resize, shot, wait


def lum(rgb):
    def lin(c):
        c /= 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
    r, g, b = (lin(c) for c in rgb[:3])
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ratio(a, b):
    hi, lo = max(lum(a), lum(b)), min(lum(a), lum(b))
    return (hi + 0.05) / (lo + 0.05)


LINES = """
const css = (c) => { const srgb = c.startsWith('color('); const m = c.replace('srgb', '').match(/[\\d.]+/g).map(Number); const k = srgb ? 255 : 1; return [m[0] * k, m[1] * k, m[2] * k, m.length > 3 ? m[3] : 1]; };
return [...document.querySelectorAll('.pp-np .pp-lyrics .line')].map((e) => { const r = e.getBoundingClientRect(), s = getComputedStyle(e);
  return { current: e.getAttribute('aria-current') === 'true', x: r.left, y: r.top, w: r.width, h: r.height, color: css(s.color), size: parseFloat(s.fontSize) }; })
  .filter((l) => l.y > 120 && l.y + l.h < innerHeight - 110);
"""


def measure(d):
    """Worst contrast for the current line and for the others: ink composited over the background
    in each line's own padding strip (no glyphs there), keeping the brightest background met."""
    image = Image.open(io.BytesIO(d.get_screenshot_as_png())).convert("RGB")
    scale = image.width / js(d, "return innerWidth")
    worst = {True: 99.0, False: 99.0}
    brightest = (0, 0, 0)
    for line in js(d, LINES):
        strip = image.crop((int(line["x"] * scale), int(line["y"] * scale), int((line["x"] + line["w"]) * scale), int((line["y"] + 5) * scale)))
        pixels = sorted(strip.get_flattened_data(), key=lum)
        bg = pixels[len(pixels) // 2]  # the blur is smooth: the median is the background, whatever strays into the strip
        brightest = max(brightest, bg, key=lum)
        r, g, b, a = line["color"]
        ink = tuple(a * c + (1 - a) * k for c, k in zip((r, g, b), bg))
        worst[line["current"]] = min(worst[line["current"]], ratio(ink, bg))
    return worst[True], worst[False], brightest


def main():
    log = Log("np-lyrics-contrast.txt", "Now Playing lyrics layouts, real window, mock data: layout facts and measured contrast")
    with app(size=(1440, 900)) as d:
        js(d, "document.querySelector('.pp-transport__open').click()")
        wait(d, "return !!document.querySelector('.pp-np__side')", 5)
        big = js(d, "return document.querySelector('.pp-np__cover').getBoundingClientRect().width")
        keys(d, "l")
        wait(d, "return !!document.querySelector('.pp-np .pp-lyrics--split .line')", 5)
        log.note(js(d, "return document.getAnimations().filter((a) => a.effect?.target?.closest?.('.pp-np__group')).length") == 0, "L shows lyrics with no animation (keyboard)")
        m = js(d, "const b = (s) => { const r = document.querySelector(s).getBoundingClientRect(); return [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)]; }; return { cover: b('.pp-np__cover'), side: b('.pp-np__side'), lyrics: b('.pp-np__lyrics') }")
        log.note(m["cover"][2] == 280 and m["side"][0] > m["cover"][0] + 280 and m["lyrics"][1] >= m["cover"][1] + 280 and m["lyrics"][3] > 380,
                 f"Split at 1440x900: cover shrank {big:.0f} -> {m['cover'][2]} px at top-left {m['cover'][:2]}, info beside it, lyrics {m['lyrics'][2]}x{m['lyrics'][3]} below")
        js(d, "document.querySelectorAll('.pp-np .line')[6].click()"); time.sleep(0.6)
        sizes = js(d, "const f = (s) => parseFloat(getComputedStyle(document.querySelector(s)).fontSize); return [f('.pp-np .line[aria-current=true]'), f('.pp-np .line:not([aria-current])')]")
        log.note(sizes == [28, 20], f"Split type: current line {sizes[0]} px, others {sizes[1]} px; {shot(d, 'lyrics-split-1440.png').name}")
        # Pointer on the layout switch: the cover and info slide (FLIP), 220 ms.
        from selenium.webdriver.common.action_chains import ActionChains
        ActionChains(d).move_to_element(d.find_element("css selector", ".pp-np [aria-label='Lyrics layout'] [data-value=immersive]")).click().perform()
        anims = js(d, "return document.getAnimations().filter((a) => a.effect?.target?.closest?.('.pp-np__group')).map((a) => [a.effect.getTiming().duration, a.effect.getKeyframes()[0].transform || 'opacity'])")
        slides = [a for a in anims if a[0] == 220]
        log.note(len(slides) == 3 and any('scale' in a[1] for a in slides), f"pointer switch to Immersive slides the cover and info over 220 ms: {slides}")
        wait(d, "return document.querySelector('.pp-np').dataset.lyrics === 'immersive'", 3); time.sleep(0.5)
        sizes = js(d, "const f = (s) => parseFloat(getComputedStyle(document.querySelector(s)).fontSize); return [f('.pp-np .line[aria-current=true]'), f('.pp-np .line:not([aria-current])')]")
        m = js(d, "const b = (s) => { const r = document.querySelector(s).getBoundingClientRect(); return [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)]; }; return { cover: b('.pp-np__cover'), lyrics: b('.pp-np__lyrics'), h: innerHeight, blur: getComputedStyle(document.querySelector('.pp-np__bg')).filter }")
        log.note(sizes == [32, 24] and m["cover"][2] == 56 and m["cover"][1] > m["h"] - 110 and m["lyrics"][3] > m["h"] - 200 and "blur(48px)" in m["blur"],
                 f"Immersive: current {sizes[0]} px, others {sizes[1]} px, lyrics {m['lyrics'][3]} px tall of {m['h']}, cover {m['cover'][2]} px bottom-left, background {m['blur']}")
        js(d, "document.querySelector('.pp-np [aria-label=\"Back to library\"]').click()"); time.sleep(0.3)
        js(d, "document.querySelector('.pp-transport__open').click()")
        wait(d, "return document.querySelector('.pp-np')?.dataset.lyrics === 'immersive'", 3)
        log.note(True, "closing and reopening Now Playing keeps lyrics on and Immersive")

        for mode in ("dark", "light", "black"):
            applied = d.execute_async_script("const done = arguments[arguments.length - 1], I = window.__TAURI_INTERNALS__; I.invoke('theme_get', {systemDark: true}).then((p) => I.invoke('theme_set', {settings: {...p.settings, mode: arguments[0]}})).then(() => setTimeout(() => done(document.documentElement.dataset.ppMode), 500), (e) => done('error: ' + e))", mode)
            for size in ((1440, 900), (1000, 700)):
                resize(d, *size)
                for index in (0, 3, 6, 9):
                    title = d.execute_async_script("""
                        const done = arguments[arguments.length - 1], index = arguments[0], p = window.__ppProof.player;
                        p.queue().then((q) => p.playQueueItem(q[index].queueId).then(() => p.pause()).then(() => p.seek(40, q[index].queueId)))
                          .then(() => setTimeout(() => done(document.querySelector('.pp-np__title').textContent), 900), (e) => done('error: ' + e));
                    """, index)
                    wait(d, "return !!document.querySelector('.pp-np .line[aria-current=true]')", 5); time.sleep(0.4)
                    current, rest, bg = measure(d)
                    name = shot(d, f"lyrics-immersive-{mode}-{size[0]}-{index}.png").name
                    log.note(applied == mode and current >= 4.5 and rest >= 4.5, f"{mode} {size[0]}x{size[1]} “{title[:28]}”: current line {current:.1f}:1, other lines (55%) {rest:.1f}:1 over the brightest background {bg}; {name}")
        log.note(not errors(d), f"no page errors: {errors(d)}")
    return log.done()


if __name__ == "__main__":
    sys.exit(main())

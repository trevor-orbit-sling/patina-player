"""Run with Python 3, browser-harness on PATH, and CHROME_BIN or a Chromium installation."""
import base64
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import threading
import time

PROOF = Path(__file__).resolve().parent
ROOT = PROOF.parent


def contrast(foreground, scrim, dim, opacity=1):
    def channels(css):
        return [float(n) for n in re.findall(r"[\d.]+", css)]

    def over(top, bottom):
        r, g, b, a = top
        return [c * a + bg * (1 - a) for c, bg in zip((r, g, b), bottom)]

    def luminance(rgb):
        values = [c / 255 for c in rgb]
        linear = [s / 12.92 if s <= .04045 else ((s + .055) / 1.055) ** 2.4 for s in values]
        return sum(v * w for v, w in zip(linear, (.2126, .7152, .0722)))

    # White art is the worst possible background, regardless of blur or pan.
    surface = over(channels(scrim), [255] * 3)
    bg = over(channels(dim), surface)
    fg = over(channels(dim), over(channels(foreground) + [opacity], surface))
    return (luminance(fg) + .05) / (luminance(bg) + .05)


def capture(url):
    from browser_harness.helpers import activate_tab, cdp, close_tab, drain_events, goto_url, js, new_tab, wait_for_load

    tab = new_tab()
    activate_tab(tab)  # Hidden tabs can defer image decoding and compositor animations.
    errors = []
    def inspect_events():
        for event in drain_events():
            method, params = event["method"], event["params"]
            if (method == "Runtime.exceptionThrown" or
                (method == "Runtime.consoleAPICalled" and params["type"] == "error") or
                (method == "Log.entryAdded" and params["entry"]["level"] == "error") or
                (method == "Network.requestWillBeSent" and not params["request"]["url"].startswith(url + "/"))):
                errors.append((method, params))

    def save(state, size):
        data = cdp("Page.captureScreenshot", format="webp", quality=92)["data"]
        (PROOF / f"{state}-{size}.webp").write_bytes(base64.b64decode(data))

    try:
        for domain in ("Runtime", "Network", "Log", "Page"):
            cdp(domain + ".enable")
        for width, height in ((1920, 1080), (1280, 720)):
            size = f"{width}x{height}"
            cdp("Emulation.setDeviceMetricsOverride", width=width, height=height, deviceScaleFactor=1, mobile=False)
            lowest = 21
            for scene in ("playing", "paused", "idle", "long", "pale", "dark", "lyrics"):
                goto_url(url + "/index.html?mock" + ("" if scene == "playing" else "&scene=" + scene))
                wait_for_load()
                js("document.fonts.ready.then(() => true)")
                assert js("[innerWidth, innerHeight]") == [width, height]
                if scene == "idle":
                    assert js("!document.querySelector('#idle').hidden && !document.querySelector('.scene')")
                else:
                    for _ in range(100):
                        if js("document.querySelector('.sleeve img')?.naturalWidth > 0"): break
                        time.sleep(.05)
                    else:
                        inspect_events()
                        raise AssertionError(f"{scene}: sleeve failed to decode; errors={errors}")
                    js("Promise.all([...document.images].map(i => i.decode())).then(() => true)")
                    assert js("!document.querySelector('#idle').checkVisibility()")
                    assert js("document.body.dataset.state") == ("PAUSED" if scene == "paused" else "PLAYING")
                    assert js("document.querySelector('.lyrics').hidden") == (scene != "lyrics")
                    assert js("document.querySelector('.next').hidden") == (scene == "lyrics")
                    placement = js("""(() => {
                      const rect = s => document.querySelector(s).getBoundingClientRect();
                      const cover = rect('.sleeve'), lyrics = !document.querySelector('.lyrics').hidden;
                      return {
                        top: Math.abs(rect('.title').top - cover.top),
                        bottom: Math.abs(rect(lyrics ? '.times' : '.next').bottom - cover.bottom),
                        factsGap: (rect('.rail').top - rect('.quality').bottom) / innerHeight,
                        fullVeil: rect('.info').left >= rect('.veil').left + .48 * rect('.veil').width
                      };
                    })()""")
                    assert placement["top"] < 1 and placement["bottom"] < 1, placement
                    assert 0 <= placement["factsGap"] <= .02 and placement["fullVeil"], placement
                    if scene == "lyrics":
                        assert js("document.querySelector('.current').textContent") == "I count the windows on the hillside"
                        assert js("""(() => {
                          const rect = el => el.getBoundingClientRect(), box = rect(document.querySelector('.lines'));
                          const visible = [...document.querySelectorAll('.lines p')].map(rect)
                            .filter(r => r.bottom > box.top + 1 && r.top < box.bottom - 1);
                          return visible.length === 9 && Math.abs(visible[0].top - box.top) < 1 &&
                            Math.abs(visible[8].bottom - box.bottom) < 1 &&
                            Math.abs(rect(document.querySelector('.current')).top - visible[4].top) < 1;
                        })()""")
                    if scene == "long":
                        assert js("document.querySelector('.byline').scrollHeight > document.querySelector('.byline').clientHeight")
                        assert js("document.querySelector('.quality').getBoundingClientRect().bottom < document.querySelector('.rail').getBoundingClientRect().top")
                    if scene == "paused":
                        time.sleep(1.05)  # Finish the real dim transition.
                    colors = js("""(() => {
                      const style = s => getComputedStyle(document.querySelector(s));
                      return [style('.veil').backgroundColor, getComputedStyle(document.body, '::after').backgroundColor,
                        ...['.title', '.status', '.byline', '.quality', '.times', '.caption'].map(s => style(s).color)];
                    })()""")
                    for color in colors[2:]:
                        lowest = min(lowest, contrast(color, colors[0], colors[1]))
                    if scene == "lyrics":
                        masked = js("""(() => {
                          const style = s => getComputedStyle(document.querySelector(s));
                          return [style('.lines p').color, Number(style('.lyrics').getPropertyValue('--lyric-mask-alpha'))];
                        })()""")
                        lowest = min(lowest, contrast(masked[0], colors[0], colors[1], masked[1]))
                    assert lowest >= 4.5, lowest
                save(scene, size)
                inspect_events()
                if scene == "playing":
                    # Freeze the actual compositor animation between two decoded sleeves.
                    js("""new Promise(resolve => {
                      const root = document.querySelector('#tracks');
                      const observer = new MutationObserver(() => {
                        const fade = root.lastElementChild.getAnimations()[0];
                        if (!fade) return;
                        observer.disconnect();
                        fade.pause(); fade.currentTime = fade.effect.getTiming().duration / 2;
                        resolve(true);
                      });
                      observer.observe(root, {childList:true});
                      document.dispatchEvent(new KeyboardEvent('keydown', {key:'ArrowRight'}));
                    })""")
                    assert js("getComputedStyle(document.querySelector('.scene:last-child')).opacity") == "0.5"
                    delta = js("""Math.max(...['.sleeve','.title','.rail','.next'].flatMap(selector => {
                      const [a,b] = [...document.querySelectorAll(selector)].map(n => n.getBoundingClientRect());
                      return [Math.abs(a.x-b.x), Math.abs(a.y-b.y), Math.abs(a.width-b.width)];
                    }))""")
                    assert delta == 0, delta
                    save("crossfade", size)
                    js("document.querySelector('.scene:last-child').getAnimations()[0].finish()")
                    assert js("document.querySelector('.scene:last-child .title').textContent") == "Soundings"
            print(f"{size}: 8 frames, crossfade opacity 0.5, anchor delta {delta}px, minimum text contrast {lowest:.2f}:1")
        # Stop the fixture clock before advancing one cue and sampling the real scroll.
        js("document.dispatchEvent(new KeyboardEvent('keydown', {code:'Space'}))")
        assert js("""import('./view.js').then(async ({tick}) => {
          const lines = document.querySelector('.lines');
          const start = lines.scrollTop, step = parseFloat(getComputedStyle(lines.firstChild).lineHeight);
          tick(99.1, 272);
          let moved = false;
          for (let frame = 0; frame < 90; frame++) {
            await new Promise(requestAnimationFrame);
            const distance = lines.scrollTop - start;
            if (distance > 0 && distance < step - 1) moved = true;
            if (Math.abs(distance - step) < 1) return moved;
          }
          return false;
        })""")
        # Exercise the production cue follower in both directions.
        assert js("""import('./view.js').then(({tick}) => {
          const active = () => document.querySelector('.current').textContent;
          tick(105, 272);
          const last = active();
          tick(80, 272);
          return last === 'Your coat still smells of cedar' && active() === 'One last lamp along the quay';
        })""")
        # Advance Chromium's clock through the mock cycle and ten-minute pause.
        goto_url(url + "/?mock")
        wait_for_load()
        cdp("Emulation.setVirtualTimePolicy", policy="advance", budget=16800)
        for _ in range(100):
            if js("document.querySelector('.scene:last-child .title')?.textContent") == "Soundings": break
            time.sleep(.05)
        else: raise AssertionError("Mock did not advance automatically")
        js("document.dispatchEvent(new KeyboardEvent('keydown', {code:'Space'}))")
        cdp("Emulation.setVirtualTimePolicy", policy="advance", budget=601500)
        for _ in range(100):
            if js("document.body.classList.contains('deep-pause')"): break
            time.sleep(.05)
        else: raise AssertionError("Long-pause dim did not engage")
        assert js("getComputedStyle(document.querySelector('.backdrop')).animationPlayState") == "paused"
        js("document.dispatchEvent(new KeyboardEvent('keydown', {code:'Space'}))")
        assert js("!document.body.classList.contains('deep-pause') && document.body.dataset.state === 'PLAYING'")
        print("Nine complete lyric rows, smooth cue advance, automatic track change, forward/backward lyric seeks, ten-minute dim and resume passed")
        inspect_events()
        assert not errors, errors
        print("0 console errors, uncaught exceptions or external requests")
    finally:
        close_tab(tab)


class QuietHandler(SimpleHTTPRequestHandler):
    def do_GET(self):
        prefix = "/patina-player/cast-receiver/"
        if not self.path.startswith(prefix):
            self.send_error(404)
            return
        self.path = self.path[len(prefix) - 1:]
        super().do_GET()

    def log_message(self, *args):
        pass


def run():
    chrome = os.environ.get("CHROME_BIN") or shutil.which("chromium") or shutil.which("google-chrome-stable")
    if not chrome or not shutil.which("browser-harness"):
        raise SystemExit("Set CHROME_BIN to Chromium and install browser-harness.")
    with tempfile.TemporaryDirectory(prefix=".qa-", dir=ROOT) as scratch, ThreadingHTTPServer(
        ("127.0.0.1", 0), partial(QuietHandler, directory=ROOT)
    ) as server:
        profile = Path(scratch) / "profile"
        env = dict(os.environ, BH_RECORD="0", BH_TELEMETRY="0", BU_NAME="patina-" + Path(scratch).name[4:],
                   BH_RUNTIME_DIR=scratch, BH_TMP_DIR=scratch)
        process = subprocess.Popen([chrome, "--headless", "--disable-gpu", "--disable-background-networking",
                                    "--disable-dev-shm-usage", "--no-first-run", "--remote-debugging-port=0",
                                    "--user-data-dir=" + str(profile), "about:blank"],
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            port_file = profile / "DevToolsActivePort"
            for _ in range(100):
                if port_file.exists(): break
                if process.poll() is not None: raise RuntimeError("Chromium exited before CDP was ready")
                time.sleep(.1)
            port = port_file.read_text().splitlines()[0]
            env.pop("BU_CDP_WS", None)
            env.update(BU_CDP_URL="http://127.0.0.1:" + port)
            url = "http://127.0.0.1:" + str(server.server_port) + "/patina-player/cast-receiver"
            source = f"import runpy\nrunpy.run_path({str(Path(__file__).resolve())!r})['capture']({url!r})"
            subprocess.run(["browser-harness"], input=source, text=True, env=env, check=True, timeout=160)
        finally:
            subprocess.run(["browser-harness", "--reload"], env=env, stdout=subprocess.DEVNULL)
            process.terminate()
            process.wait(timeout=10)
            server.shutdown()


if __name__ == "__main__":
    run()

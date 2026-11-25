import base64
import json
import os
import time
from PIL import Image
from pathlib import Path

root = Path.cwd()
out = Path(
    os.environ.get(
        "PATINA_PROOF_REFERENCE_DIR", root / "app-native/proof/polish/reference"
    )
)
out.mkdir(parents=True, exist_ok=True)
baseline = {t["targetId"] for t in list_tabs()}
target = new_tab()
activate_tab(target)
routes = {
    "album": "album?id=satchidananda",
    "artist": "artist?id=ar0",
    "artists": "artists",
    "album-artists": "album-artists",
    "genres": "genres",
    "genre": "albums?genre=g0",
    "playlists": "playlists",
    "playlist": "playlist?id=p0",
    "settings-general": "settings?section=general",
    "settings-playback": "settings?section=playback",
    "settings-about": "settings?section=about",
    "settings-server": "settings?section=server",
    "library": "albums",
}
try:
    for w, h in [(1280, 800), (1744, 921)]:
        for m in ["light", "dark", "black"]:
            goto_url("http://127.0.0.1:1420/mini?mock=demo")
            js("sessionStorage.clear();localStorage.clear()")
            cdp(
                "Emulation.setDeviceMetricsOverride",
                width=w,
                height=h,
                deviceScaleFactor=1,
                mobile=False,
            )
            goto_url(
                (root / "design/master.html").as_uri()
                + f"?only=home&mode={m}&colour=verdigris"
            )
            time.sleep(0.8)
            colors = js(
                "Object.fromEntries(JSON.parse(document.querySelector('#pp-schemes').textContent).roles.map(r=>['--md-sys-color-'+r,getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-'+r)]))"
            )

            def wait(expr):
                for i in range(100):
                    if js(expr):
                        return
                    time.sleep(0.08)
                raise RuntimeError(expr)

            def snap(page):
                time.sleep(0.3)
                (out / f"web-{page}-{m}-{w}x{h}.webp").write_bytes(
                    base64.b64decode(
                        cdp("Page.captureScreenshot", format="webp", quality=90)["data"]
                    )
                )

            def theme():
                js(
                    "for (const [k,v] of Object.entries("
                    + json.dumps(colors)
                    + ")) document.documentElement.style.setProperty(k,v);document.documentElement.dataset.ppMode='"
                    + m
                    + "';"
                )

            def click(sel):
                exp = "document.querySelector(" + json.dumps(sel) + ")"
                wait("!!" + exp)
                js(exp + ".click()")

            def route(path):
                goto_url(
                    "http://127.0.0.1:1420/"
                    + path
                    + ("&" if "?" in path else "?")
                    + "mock=demo"
                )
                wait("!!document.querySelector('.pp-transport__open')")
                theme()

            route("")
            js("sessionStorage.clear();localStorage.clear()")
            for page, url in routes.items():
                route(url)
                snap(page)
                if page == "library":
                    name = f"web-library-{m}-{w}x{h}.webp"
                    with Image.open(out / name) as im:
                        im.crop((0, h - 72, w, h)).save(
                            out / name.replace("web-library", "web-transport"),
                            quality=95,
                        )
            route("albums")
            q = "#pp-queue-toggle"
            if js(
                "document.querySelector('#pp-queue-toggle').getAttribute('aria-pressed')!=='true'"
            ):
                click(q)
            snap("queue")
            click(q)
            click(".pp-server")
            snap("server-popover")
            route("")
            js(
                "const e=document.querySelector('.pp-tile');const r=e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,button:2,clientX:r.x+60,clientY:r.y+45}))"
            )
            snap("context-menu")
            route("albums")
            click(".pp-filterfield input")
            js(
                "const e=document.querySelector('.pp-filterfield input');e.value='no album named zzpolish';e.dispatchEvent(new Event('input',{bubbles:true}));"
            )
            time.sleep(0.45)
            snap("no-results")
            route("settings?section=general")
            js(
                "Array.from(document.querySelectorAll('button')).find(e=>e.textContent.trim().startsWith('Clear cache')).click()"
            )
            snap("confirm")
            goto_url("http://127.0.0.1:1420/?mock=demo")
            wait("!!document.querySelector('.pp-transport__open')")
            theme()
            click(".pp-transport__open")
            wait("!!document.querySelector('.pp-np__cover')")
            theme()
            snap("now-playing")
            click(".pp-np__quality .q-chip")
            snap("quality")
            js("document.querySelector('.q-pop:popover-open').hidePopover()")
            click(".pp-np__album button")
            snap("info-album")
            js("document.querySelectorAll(':popover-open').forEach(e=>e.hidePopover())")
            click(".pp-np__artist button")
            snap("info-artist")
            js("document.querySelectorAll(':popover-open').forEach(e=>e.hidePopover())")
            click(".pp-np__cover")
            wait("!!document.querySelector('.pp-np__lyrics')")
            js(
                "Array.from(document.querySelectorAll('.pp-np__layout button')).find(x=>x.textContent.trim()==='Split')?.click()"
            )
            snap("lyrics-split")
            js(
                "Array.from(document.querySelectorAll('.pp-np__layout button')).find(x=>x.textContent.trim()==='Immersive')?.click()"
            )
            snap("lyrics-immersive")
            cdp(
                "Emulation.setDeviceMetricsOverride",
                width=400,
                height=160,
                deviceScaleFactor=1,
                mobile=False,
            )
            goto_url("http://127.0.0.1:1420/mini?mock=demo")
            wait("!!document.querySelector('.pp-miniplayer')")
            theme()
            snap("mini")
            cdp(
                "Emulation.setDeviceMetricsOverride",
                width=w,
                height=h,
                deviceScaleFactor=1,
                mobile=False,
            )
            goto_url("http://127.0.0.1:1420/?mock=demo")
            js("sessionStorage.clear();localStorage.clear()")
            goto_url("http://127.0.0.1:1420/?mock=firstrun")
            wait("!!document.querySelector('.pp-onboard .pp-btn--primary')")
            theme()
            snap("welcome")
            click(".pp-onboard .pp-btn--primary")
            wait("!!document.querySelector('input[type=url]')")

            def fill(sel, val):
                js(
                    "var e=document.querySelector("
                    + json.dumps(sel)
                    + ");e.value="
                    + json.dumps(val)
                    + ";e.dispatchEvent(new Event('input',{bubbles:true}))"
                )

            fill("input[type=url]", "http://127.0.0.1:4533")
            fill("input[autocomplete=username]", "admin")
            snap("connect")
            fill("input[autocomplete=current-password]", "mock-profile")
            click("button[role=switch]")
            click(".pp-onboard .pp-btn--primary")
            wait("!!document.querySelector('.pp-syncbox')")
            snap("sync")
            click(".pp-onboard .pp-btn--primary")
            wait(
                "document.querySelector('.pp-steps__step.is-current').textContent.includes('Appearance')"
            )
            snap("personalise")
            print(w, m, flush=True)
finally:
    if target not in baseline:
        close_tab(target)

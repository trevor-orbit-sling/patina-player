"""Run through master.sh, which supplies browser-harness with a private CDP endpoint."""
import base64
import time
from pathlib import Path

repo = Path.cwd()
gallery = repo / "crates/pp-ui-gallery"
url = (repo / "design/master.html").as_uri()
baseline = {tab["targetId"] for tab in list_tabs(include_chrome=True)}

def capture(path, clip):
    frame = cdp("Page.captureScreenshot", format="png", captureBeyondViewport=True, clip=clip)
    path.write_bytes(base64.b64decode(frame["data"]))

try:
    new_tab(url + "?only=components")
    wait_for_load()
    cdp("Emulation.setDeviceMetricsOverride", width=1360, height=900, deviceScaleFactor=1, mobile=False)
    for seed in ["verdigris", "rose"]:
        for mode in ["light", "dark", "black"]:
            goto_url(f"{url}?only=components&mode={mode}&colour={seed}")
            wait_for_load()
            time.sleep(0.5)
            assert js("document.documentElement.dataset.ppMode") == mode
            assert js("document.querySelectorAll('#components .mp-spec').length") == 10
            height = js("Math.ceil(document.querySelector('#components').getBoundingClientRect().bottom)")
            capture(gallery / "proof" / f"master-{seed}-{mode}.png",
                    dict(x=0, y=0, width=1360, height=height, scale=1))

    # Stand-in artwork only. Render exactly the same CSS illustration as the master.
    for album in ["heaven", "blue", "idler", "knives", "green", "lamp", "satchidananda", "illinois"]:
        js(f"""(()=>{{
            const node = document.createElement('div');
            node.id='art-sample'; node.innerHTML=cover(A['{album}']);
            node.style='position:fixed;top:0;left:0;z-index:1000;width:192px;height:192px';
            node.firstElementChild.style.cssText+=';width:192px;height:192px;border-radius:0;display:block';
            document.body.appendChild(node);
        }})()""")
        capture(gallery / "assets" / f"{album}.png", dict(x=0,y=0,width=192,height=192,scale=1))
        js("document.querySelector('#art-sample').remove()")
finally:
    for tab in list_tabs(include_chrome=True):
        if tab["targetId"] not in baseline:
            close_tab(tab["targetId"])

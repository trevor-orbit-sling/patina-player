"""Exercise the comparison controls and save full side-by-side review plates."""
import base64
import time
from pathlib import Path

proof = Path("crates/pp-ui-gallery/proof").resolve()
baseline = {tab["targetId"] for tab in list_tabs(include_chrome=True)}
try:
    new_tab((proof / "index.html").as_uri())
    wait_for_load()
    cdp("Emulation.setDeviceMetricsOverride", width=2000, height=940, deviceScaleFactor=1, mobile=False)
    for seed in ["verdigris", "rose"]:
        for mode in ["light", "dark", "black"]:
            for page in ["controls", "inputs", "library", "feedback"]:
                for name, value in [("seed", seed), ("mode", mode), ("page", page)]:
                    js(f"document.getElementById('{name}').value='{value}'")
                js("document.getElementById('page').dispatchEvent(new Event('change'))")
                for _ in range(60):
                    if js("Array.from(document.images).every(i => i.complete && i.naturalWidth > 0)"):
                        break
                    time.sleep(0.05)
                else:
                    raise RuntimeError(f"Missing rendered image: {seed} {mode} {page}")
                if seed == "verdigris" and page == "library":
                    js("scrollReference()")
                    frame = cdp("Page.captureScreenshot", format="png")
                    (proof / f"comparison-{mode}.png").write_bytes(base64.b64decode(frame["data"]))
    print("PASS all 24 native / master combinations")
finally:
    for tab in list_tabs(include_chrome=True):
        if tab["targetId"] not in baseline:
            close_tab(tab["targetId"])

import base64, time
from pathlib import Path

root = Path.cwd()
out = root / "app-native/proof/polish/reference"
out.mkdir(exist_ok=True)
baseline = {t["targetId"] for t in list_tabs()}
target = new_tab()
activate_tab(target)
try:
    for w, h in [(1280, 800), (1744, 921)]:
        cdp(
            "Emulation.setDeviceMetricsOverride",
            width=w,
            height=h,
            deviceScaleFactor=1,
            mobile=False,
        )
        for mode in ("light", "dark", "black"):
            for section in (
                "home",
                "albums",
                "tracks",
                "jump",
                "nowplaying",
                "transport",
                "settings",
                "onboarding",
                "general-settings",
                "servers",
                "server-block",
                "diagnostics",
                "components",
            ):
                name = out / f"{section}-{mode}-{w}x{h}.webp"
                if name.exists():
                    continue
                goto_url(
                    (root / "design/master.html").as_uri()
                    + f"?only={section}&mode={mode}&colour=verdigris&chrome=integrated"
                )
                for i in range(80):
                    if js("document.documentElement?.dataset.only") == section:
                        break
                    time.sleep(0.1)
                else:
                    raise RuntimeError(section)
                time.sleep(0.38)
                name.write_bytes(
                    base64.b64decode(
                        cdp(
                            "Page.captureScreenshot",
                            format="webp",
                            quality=87,
                            _response_timeout=60,
                        )["data"]
                    )
                )
            print(mode, w, flush=True)
finally:
    if target not in baseline:
        close_tab(target)

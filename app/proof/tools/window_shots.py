"""Screenshots of the real window as the desktop compositor shows it (GNOME Wayland), not the webview's
own render and not Chromium.

grim does not work on GNOME and gnome-screenshot is not installed here, so this asks the desktop's
screenshot portal for the whole screen and crops the window out. The window is found by matching
the webview's own screenshot against the screen (OpenCV template match). Whole-screen captures are
deleted at once; they may show other windows.

Each crop is also compared with the webview's own screenshot. If something covered the window, the
two would disagree and the shot is marked.

Run:  uv run --with selenium --with pillow --with opencv-python-headless python app/proof/tools/window_shots.py
"""
import subprocess, sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
from drive import PROOF, app, goto, js, role, settle, shot
from PIL import Image, ImageChops, ImageStat
from selenium.webdriver.common.by import By

TOOLS = Path(__file__).parent
scratch = Path(tempfile.mkdtemp(prefix="pp-shots-"))

def screen():
    path = scratch / "screen.png"
    subprocess.run(["/usr/bin/python3", str(TOOLS / "portal_shot.py"), str(path), "8"], check=True, capture_output=True)
    image = Image.open(path).convert("RGB"); image.load()
    path.unlink()
    return image

def chip(d, group, label):
    d.find_element(By.XPATH, f"//*[@role='radiogroup'][@aria-label='{group}']//button[normalize-space()='{label}']").click()

lines = []
with app(size=(1280, 800)) as d:
    goto(d, "/settings"); chip(d, "Theme mode", "Light"); settle(d, 600)
    import cv2, numpy as np
    whole = screen()
    own = Image.open(shot(d, "scratch-own.png")).convert("RGB")
    score = cv2.matchTemplate(np.asarray(whole), np.asarray(own), cv2.TM_SQDIFF_NORMED)
    worst, _, (x, y), _ = cv2.minMaxLoc(score)
    box = (x, y, x + own.width, y + own.height)
    lines.append(f"screen {whole.size[0]}x{whole.size[1]}; window found at x={x} y={y}, {own.width}x{own.height} px (match error {worst:.4f}, 0 is exact)")
    print(lines[-1], flush=True)
    assert own.size == (1280, 800) and worst < 0.01, (own.size, worst)

    def capture(name):
        settle(d, 600)
        real = screen().crop(box)
        real.save(PROOF / name)
        own = Image.open(shot(d, "scratch-own.png")).convert("RGB")
        gap = sum(ImageStat.Stat(ImageChops.difference(real, own)).mean) / 3
        lines.append(f"{name}: mode={js(d, 'return document.documentElement.dataset.ppMode')} primary={role(d, 'primary')} surface={role(d, 'surface')} "
                     f"track='{js(d, 'return document.querySelector(\".pp-now__title\").textContent')}' compositor-vs-webview mean pixel gap {gap:.2f}/255"
                     f"{'' if gap < 3 else '  <-- window was covered or mid-fade, retake'}")
        print(lines[-1], flush=True)

    capture("window-settings-light-warm.png")
    for mode in ["Light", "Dark", "Black"]:
        goto(d, "/settings"); chip(d, "Theme mode", mode); goto(d, "/")
        # track 1 is the warm cover (Journey in Satchidananda), track 2 the cool one (A Case of You)
        while js(d, "return document.querySelector('.pp-now__title').textContent") != "Journey in Satchidananda":
            js(d, "document.querySelector('.pp-transport [aria-label=\"Previous\"]').click()"); time.sleep(0.1)
        capture(f"window-{mode.lower()}-warm-cover.png")
        js(d, "document.querySelector('.pp-transport [aria-label=\"Next\"]').click()")
        capture(f"window-{mode.lower()}-cool-cover.png")
    goto(d, "/tracks"); capture("window-black-tracks.png")
    goto(d, "/albums"); capture("window-black-albums.png")
    goto(d, "/settings"); chip(d, "Theme mode", "Dark"); capture("window-settings-dark-cool.png")

(PROOF / "window-shots.txt").write_text("\n".join(lines) + "\n")

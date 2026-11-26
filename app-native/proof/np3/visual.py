"""Capture the native §9 layout, wrap bounds, cover changes and playback drift."""
import argparse
import json
import sys
import time
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from interactions import ROOT, Session, Walk, mockup_fixture, until


def capture(walk, name):
    path = HERE / (name + ".png")
    walk.session.capture(path)
    with Image.open(path) as source:
        shot = source.crop((0, 0, *walk.dimensions())).convert("RGB")
    shot.save(path)
    return shot


def strip(frames, path):
    strip = Image.new("RGB", (len(frames) * 420, 248))
    draw = ImageDraw.Draw(strip)
    for i, (label, frame) in enumerate(frames):
        strip.paste(frame.resize((420, 222), Image.Resampling.LANCZOS), (420 * i, 0))
        draw.text((420 * i + 10, 228), label, fill="white")
    strip.save(path)


def stop(walk):
    walk.app.terminate()
    walk.app.wait(15)


def wrap(walk, size):
    # Three neighbours with distinct word boundaries, widths and scripts.
    lines = [
        "Before the city wakes",
        "朝の光が窓から差し込んで、街は少しずつ目を覚ましていく",
        "This life is something that is more than a lie, and every day I wake to find the morning light across the open water",
        "The evening train is waiting for us",
        "Under the trees",
    ]
    path = walk.session.profile / "wrapped-cues.json"
    path.write_text(json.dumps(list(zip((0, 30, 60, 90, 120), lines))))
    walk.session.env.update(PP_FIXTURE_CUES=str(path), PP_FIXTURE_SIZE=size, PP_FIXTURE_MODE="dark")
    if size == "1000x700":
        walk.session.env.pop("PP_FIXTURE_MAXIMIZED", None)
    walk.start(log="wrap-" + size)
    until(lambda: walk.dimensions() == tuple(map(int, size.split("x"))), "Unexpected wrap fixture size")
    walk.node("Line 3 of 5")
    walk.point(28, 30)
    shot = capture(walk, "wrap-" + size)
    image = np.asarray(shot)
    area = walk.rect(walk.node("Lyrics lines"))
    boxes = [walk.rect(walk.node(line, ("button",))) for line in lines]
    for r in boxes:
        assert r.width >= area.width - 2, (size, r.width, area.width)
    assert boxes[2].height > boxes[3].height * 1.8, "Wrapped active cue lost its measured height"
    for a, b in zip(boxes, boxes[1:]):
        assert a.y + a.height <= b.y + 1, "Lyric hit rectangles overlap"
        boundary = a.y + a.height
        if area.y + 4 < boundary < area.y + area.height - 4:
            gap = image[boundary - 2:boundary + 2, area.x:area.x + area.width]
            assert gap.max() < 150, f"Painted lyric text crosses row boundary at {boundary}"
    r = boxes[2]
    ink = image[max(area.y,r.y):min(area.y+area.height,r.y+r.height), r.x:r.x+r.width].min(axis=2) > 150
    yy, xx = np.where(ink)
    assert len(yy) and xx.max() > r.width * .75
    assert yy.max() - yy.min() > 36, "Expected multiple painted lines"
    print("PASS variable wrapped rows and clear pixel gutters", size, [r.height for r in boxes], flush=True)
    stop(walk)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("part", choices=["matrix", "wrap", "drift", "changes"])
    part = parser.parse_args().part
    s = Session("np3-" + part)
    try:
        s.prepare()
        w = Walk(s, ROOT / "target/debug/examples/np_fixture")
        s.env.update(mockup_fixture(s.profile), PP_FIXTURE_SIZE="1744x921", PP_FIXTURE_MAXIMIZED="1")
        if part == "wrap":
            for size in ("1744x921", "1000x700"):
                wrap(w, size)
            return
        if part == "matrix":
            for cover in ("warm", "cool"):
                s.env["PP_FIXTURE_NEXT_COVER"] = mockup_fixture(s.profile, "cool" if cover == "warm" else "warm")["PP_FIXTURE_COVER"]
                s.env.update(mockup_fixture(s.profile, cover))
                for mode in ("light", "dark", "black"):
                    s.env.update(PP_FIXTURE_MODE=mode)
                    w.start(log=mode + "-" + cover)
                    w.node("Line 14 of 40")
                    w.point(30, 30)
                    time.sleep(.45)
                    assert w.dimensions() == (1744, 921)
                    capture(w, mode + "-" + cover)
                    if mode == "dark" and cover == "warm":
                        w.click("Lyrics options")
                        w.node("Close lyrics options")
                        time.sleep(.4)
                        capture(w, "lyrics-options")
                    stop(w)
            return
        s.env["PP_FIXTURE_NEXT_COVER"] = mockup_fixture(s.profile, "cool")["PP_FIXTURE_COVER"]
        w.start(log=part)
        w.node("Line 14 of 40")
        if part == "changes":
            from transitions import changes
            changes(w, HERE, strip)
            return
        w.click("Play")
        w.point(30, 30)
        frames = []
        start = time.monotonic()
        for t in (0, 15, 30, 44):
            time.sleep(max(0, start+t-time.monotonic()))
            p = s.profile / f"drift-{t}.png"
            s.capture(p)
            frames.append((f"{t} s", Image.open(p).convert("RGB")))
        # This strip isolates the moving art from the stationary lyrics and transport.
        box = (30, 55, 1500, 160)
        crops = [np.asarray(frame.crop(box)).astype(float) for _, frame in frames]
        assert np.abs(crops[0] - crops[-1]).mean() > .4, "Background did not drift during playback"
        strip(frames, HERE / "drift.webp")
        w.click("Pause")
        samples = []
        for i in range(2):
            time.sleep(1)
            p = s.profile / f"paused-{i}.png"
            s.capture(p)
            samples.append(np.asarray(Image.open(p).crop(box)))
        assert np.array_equal(*samples), "Paused art moved"
        print("PASS moving texture and identical paused pixels", flush=True)
        stop(w)
        for flag in ("PP_FIXTURE_STATIC", "PP_FIXTURE_REDUCED_MOTION"):
            s.env[flag] = "1"
            w.start(log=flag)
            w.click("Play")
            w.point(30, 30)
            time.sleep(.6)
            samples = []
            for i in range(2):
                p = s.profile / f"{flag}-{i}.png"
                s.capture(p)
                samples.append(np.asarray(Image.open(p).crop(box)))
                time.sleep(2)
            assert np.array_equal(*samples), f"Background moved with {flag}"
            print(f"PASS static pixels during playback with {flag}", flush=True)
            stop(w)
            del s.env[flag]
    finally:
        s.close()


if __name__ == "__main__":
    main()

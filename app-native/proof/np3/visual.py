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


def strip(frames, path, detail_box=None):
    overview_height = 222
    detail_height = 104 if detail_box else 0
    label_y = overview_height + detail_height + 6
    strip = Image.new("RGB", (len(frames) * 420, label_y + 20))
    draw = ImageDraw.Draw(strip)
    for i, (label, frame) in enumerate(frames):
        strip.paste(frame.resize((420, overview_height), Image.Resampling.LANCZOS), (420 * i, 0))
        if detail_box:
            detail = frame.crop(detail_box)
            # Use the same source rectangle and scale for every frame so tiny
            # background movement remains comparable beneath the overview.
            detail = detail.resize((420, detail_height), Image.Resampling.LANCZOS)
            strip.paste(detail, (420 * i, overview_height))
        draw.text((420 * i + 10, label_y), label, fill="white")
    strip.save(path)


def stop(walk):
    walk.app.terminate()
    walk.app.wait(15)


def wrap(walk, size):
    # Three neighbours with distinct word boundaries, widths and scripts.
    lines = [
        "Before the city wakes",
        "朝の光が窓から差し込んで、街は少しずつ目を覚ましていく。" * 2,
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
    for active, script in ((2, "latin"), (1, "cjk")):
        if active == 1:
            walk.click(lines[active], ("button",))
            walk.node("Line 2 of 5")
        walk.point(28, 30)
        shot = capture(walk, f"wrap-{size}-{script}")
        image = np.asarray(shot)
        area = walk.rect(walk.node("Lyrics lines"))
        boxes = [walk.rect(walk.node(lines[i], ("button",))) for i in range(active - 1, active + 2)]
        for r in boxes:
            assert r.width >= area.width - 2, (size, script, r.width, area.width)
            assert r.y >= area.y and r.y + r.height <= area.y + area.height, (size, script, "neighbour clipped")
            pixels = image[r.y:r.y + r.height, r.x:r.x + r.width].min(axis=2) > 100
            ys, xs = np.where(pixels)
            assert len(xs) and xs.min() < 8 and xs.max() > r.width * .25, (size, script, "neighbour ink width")
            assert xs.max() < r.width - 2 and ys.min() >= 2 and ys.max() < r.height - 2, (size, script, "ink gutter")
        assert boxes[1].height > 65, (size, script, "active cue did not wrap")
        for a, b in zip(boxes, boxes[1:]):
            assert a.y + a.height <= b.y + 1, (size, script, "rows overlap")
            boundary = a.y + a.height
            if area.y + 4 < boundary < area.y + area.height - 4:
                gap = image[boundary - 2:boundary + 2, area.x:area.x + area.width]
                assert gap.max() < 150, (size, script, "ink crosses row boundary", boundary)
        r = boxes[1]
        ink = image[max(area.y, r.y):min(area.y + area.height, r.y + r.height), r.x:r.x + r.width].min(axis=2) > 150
        yy, xx = np.where(ink)
        assert len(yy) and xx.max() > r.width * .75, (size, script, "ink too narrow")
        assert yy.max() - yy.min() > 36, (size, script, "expected multiple painted lines")
        print("PASS wrapped", script, size, "rows", [r.height for r in boxes], "ink", (int(xx.min()), int(xx.max()), int(yy.min()), int(yy.max())), flush=True)
    # Clicking a cue focuses the list. Keyboard browsing pauses following;
    # Enter seeks the focused cue and resumes it.
    walk.key(107)  # End
    walk.node("Line 5 of 5")
    walk.node("Back to current line")
    walk.key(102)  # Home
    walk.node("Line 1 of 5")
    walk.key(28)  # Enter
    walk.absent("Back to current line")
    print("PASS keyboard browse and resume", size, flush=True)
    stop(walk)


def cog_pixels(walk):
    """Show the floating cog on hover/focus and prove it disappears on exit."""
    cog = walk.node("Lyrics options", ("button",))
    rect = walk.rect(cog)
    assert rect.width and rect.height, f"Missing cog pixels at {rect}"

    def crop(name):
        path = walk.session.profile / f"cog-{name}.png"
        walk.session.capture(path)
        with Image.open(path) as image:
            box = (rect.x, rect.y, rect.x + rect.width, rect.y + rect.height)
            return np.asarray(image.convert("RGB").crop(box)).copy()

    # Pointer rests in the title bar, outside the lyrics area.
    walk.point(30, 30)
    time.sleep(.3)
    hidden = crop("hidden-before")

    lines = walk.rect(walk.node("Lyrics lines"))
    walk.point(lines.x + min(80, lines.width / 3), lines.y + min(72, lines.height / 2))
    time.sleep(.3)
    hovered = crop("hovered")
    delta = np.abs(hovered.astype(np.int16) - hidden.astype(np.int16))
    changed = (delta.max(axis=2) > 8).sum()
    assert delta.mean() > 1.0 and changed > rect.width * rect.height * .12, (
        "Lyrics cog did not render on hover", float(delta.mean()), int(changed)
    )

    # Keyboard focus must expose the same control even after pointer exit.
    walk.point(30, 30)
    assert cog.get_component_iface().grab_focus(), "Could not focus lyrics cog"
    time.sleep(.2)
    focused = crop("focused")
    delta = np.abs(focused.astype(np.int16) - hidden.astype(np.int16))
    assert delta.mean() > 1.0, "Lyrics cog did not render on keyboard focus"

    # Move focus away and leave the pointer outside the lyrics area; it must hide again.
    play_button = walk.node("Play", ("button",))
    assert play_button.get_component_iface().grab_focus(), "Could not leave lyrics cog focus"
    walk.point(30, 30)
    time.sleep(.3)
    hidden_after = crop("hidden-after")
    assert np.array_equal(hidden, hidden_after), "Lyrics cog remained visible after pointer exit"
    print("PASS lyrics cog pixels appear on hover/focus and hide after pointer exit", flush=True)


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
                        cog_pixels(w)
                        w.point(30, 30)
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
        # A small background-only gradient in the gap between lyrics and cover,
        # enlarged beneath each overview frame to make the slow drift legible.
        detail_box = (1100, 120, 1200, 150)
        crops = [np.asarray(frame.crop(box)).astype(float) for _, frame in frames]
        assert np.abs(crops[0] - crops[-1]).mean() > .4, "Background did not drift during playback"
        details = [np.asarray(frame.crop(detail_box)).astype(float) for _, frame in frames]
        detail_delta = np.abs(details[0] - details[-1]).mean()
        assert detail_delta > 1, f"Magnified background detail did not change: {detail_delta:.2f}"
        strip(frames, HERE / "drift.webp", detail_box=detail_box)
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

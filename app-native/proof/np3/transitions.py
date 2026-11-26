"""Verify every recorded frame keeps the lyrics deck while the cover changes."""
import subprocess
import time
from pathlib import Path

import cv2
import numpy as np
from PIL import Image

from interactions import until


def changes(w, out, strip):
    profile = w.session.profile
    deck = w.rect(w.node("Playback position", ("slider",)))
    for index, (title, state) in enumerate((("After the Rain", "No lyrics yet for this one"),
                                            ("Field Notes", "Synced lyrics"))):
        target = w.node(lambda n: n.startswith("Next up · " + title), ("button",))
        w.point(*w.coordinates(target))
        time.sleep(.35)
        rect = w.rect(w.node("Lyrics lines"))
        before = profile / f"before-{index}.png"
        w.session.capture(before)
        # The mic glyph is present in loading, empty and ready lyric headers.
        # The balanced cover-only layout has neither the glyph nor a lyrics column.
        reference = cv2.imread(str(before), cv2.IMREAD_GRAYSCALE)
        badge = w.rect(w.node("Synced lyrics" if index == 0 else "Lyrics", ("label", "static", "text")))
        x, y = rect.x, badge.y
        glyph = reference[y-4:y+24, x:x+18]
        assert glyph.std() > 10, "No microphone ink in reference"
        folder = profile / f"frames-{index}-{time.time_ns()}"
        folder.mkdir()
        with w.session.window_stream() as node:
            with (profile / f"stream-{index}.log").open("w") as log:
                process = subprocess.Popen([
                    "gst-launch-1.0", "-q", "pipewiresrc", f"path={node}", "always-copy=true", "!",
                    "videoconvert", "!", "videorate", "!", "video/x-raw,framerate=30/1", "!",
                    "jpegenc", "quality=92", "!", "multifilesink", f"location={folder}/%04d.jpg"
                ], env=w.session.env, stdout=log, stderr=log)
                try:
                    time.sleep(.35)
                    w.button("down"); w.button("up")
                    w.node("Loading lyrics…")
                    w.node(state)
                    w.move(2, 0)
                    time.sleep(.35)
                finally:
                    process.terminate()
                    process.wait(10)
        files = sorted(folder.glob("*.jpg"))
        assert len(files) >= 24, f"Only {len(files)} frames recorded"
        samples = []
        for file in files:
            frame = cv2.imread(str(file), cv2.IMREAD_GRAYSCALE)
            # Last queue item can release one compact row of vertical space.
            search = frame[max(0,y-80):y+80, max(0,x-8):x+30]
            score = cv2.matchTemplate(search, glyph, cv2.TM_CCOEFF_NORMED).max()
            assert score > .82, f"Lyrics area disappeared in {file}: {score:.3f}"
            samples.append(frame[65:140, 35:500].mean())
        assert max(samples)-min(samples) > 2, "The background did not change"
        between = [i for i, v in enumerate(samples) if min(samples)+.6 < v < max(samples)-.6]
        assert len(set(round(samples[i], 1) for i in between)) >= 3, "No intermediate cover fade"
        selected = [0, between[0], between[len(between)//2], between[-1], len(files)-1]
        strip([(f"Frame {i+1} of {len(files)}", Image.open(files[i]).convert("RGB")) for i in selected],
              out / f"track-change-{index+1}.webp")
        assert abs(w.rect(w.node("Playback position", ("slider",))).x - deck.x) < 2
        print(f"PASS {len(files)} frames kept the lyric layout, including {len(between)} intermediate cover frames, then {state}", flush=True)

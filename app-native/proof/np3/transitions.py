"""Verify the cover fades and the reading column only folds on an empty result."""
import subprocess
import time

import cv2
from PIL import Image


def changes(w, out, strip):
    profile = w.session.profile
    for index, (title, state) in enumerate((("After the Rain", "No lyrics yet for this one"),
                                            ("Field Notes", "Synced lyrics"))):
        target = w.node(lambda n: n.startswith("Next up · " + title), ("button",))
        w.point(*w.coordinates(target))
        time.sleep(.35)
        deck = w.rect(w.node("Playback position", ("slider",)))
        initial_play = w.rect(w.node("Play", ("button",)))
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
                    # PipeWire startup can outlast the fade. Wait for a painted
                    # frame of the old track before asking the player to skip.
                    deadline = time.monotonic() + 6
                    while not (folder / "0000.jpg").exists():
                        assert process.poll() is None and time.monotonic() < deadline, "No initial frame"
                        # A static paused window only supplies a frame on damage.
                        w.point(30, 30)
                        w.point(*w.coordinates(target))
                        time.sleep(.1)
                    time.sleep(.25)
                    w.button("down"); w.button("up")
                    w.node("Loading lyrics…")
                    assert abs(w.rect(w.node("Playback position", ("slider",))).x - deck.x) < 2
                    w.node(state)
                    if index == 0:
                        w.absent("Lyrics lines")
                    else:
                        w.node("Lyrics lines")
                    w.node("Lyrics options")
                    w.point(30, 30)
                    time.sleep(.35)
                finally:
                    process.terminate()
                    process.wait(10)
        files = sorted(folder.glob("*.jpg"))
        assert len(files) >= 24, f"Only {len(files)} frames recorded"
        # The play glyph must remain visible even when the lyrics pane folds.
        # Search around both valid player anchors to allow one frame of resizing.
        final_play = w.rect(w.node("Play", ("button",)))
        first = cv2.imread(str(files[0]), cv2.IMREAD_GRAYSCALE)
        x = initial_play.x + initial_play.width // 2
        y = initial_play.y + initial_play.height // 2
        glyph = first[y-14:y+14, x-14:x+14]
        assert glyph.std() > 10, "No play glyph in initial frame"

        def visible(frame, box):
            area = frame[box.y-90:box.y+box.height+90, box.x-20:box.x+box.width+20]
            return cv2.matchTemplate(area, glyph, cv2.TM_CCOEFF_NORMED).max() > .80

        samples = []
        for file in files:
            frame = cv2.imread(str(file), cv2.IMREAD_GRAYSCALE)
            assert visible(frame, initial_play) or visible(frame, final_play), f"Missing play glyph in {file}"
            samples.append(frame[65:110, 35:500].mean())
        assert max(samples)-min(samples) > 2, "The background did not change"
        between = [i for i, v in enumerate(samples) if min(samples)+.6 < v < max(samples)-.6]
        assert len(set(round(samples[i], 1) for i in between)) >= 3, "No intermediate cover fade"
        selected = [0, between[0], between[len(between)//2], between[-1], len(files)-1]
        strip([(f"Frame {i+1} of {len(files)}", Image.open(files[i]).convert("RGB")) for i in selected],
              out / f"track-change-{index+1}.webp")
        assert abs(w.rect(w.node("Playback position", ("slider",))).x - deck.x) > 10
        print(f"PASS {len(files)} frames, including {len(between)} intermediate cover frames, then {state}", flush=True)

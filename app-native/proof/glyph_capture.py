#!/usr/bin/python3
"""Capture settled Now Playing glyphs after bursts of real playback input.

Run inside headless.sh after building the native app. Frames and references live
in the private proof profile; compare only the centre of the opaque play face so
moving artwork and hover effects do not count as glyph corruption. This checks
settled frames only; it cannot classify in-flight animation or establish the
cause of a GPU-specific corruption.
"""
import os
import subprocess
import time
from pathlib import Path

from PIL import Image, ImageChops, ImageStat
from interactions import Walk, onboard, prepare_queue, until
from session import GLib, ROOT, Session


def main():
    def warning(domain, level, message):
        if not message.removeprefix('AT-SPI: ').startswith(('AddAccessible with unknown signature', 'Unknown signature so for RemoveAccessible')):
            GLib.log_default_handler(domain, level, message, None)
    GLib.log_set_handler('atspi', GLib.LogLevelFlags.LEVEL_WARNING, warning)
    replay = os.environ.get('PP_GLYPH_REPLAY')
    session = Session(replay or 'interaction-' + Path(os.environ['XDG_RUNTIME_DIR']).name)
    config = session.profile / 'config/player'
    if not replay:
        config.mkdir()
    print(f'Frames: {session.profile.relative_to(ROOT)}', flush=True)
    try:
        session.prepare()
        w = Walk(session, ROOT / 'target/debug/patina-player-native')
        w.start()
        if not replay:
            onboard(w)
        prepare_queue(w, config, replay=bool(replay))
        w.loop_mode('Track')
        w.playback(True)
        w.click('Open Now Playing')
        time.sleep(1)
        def play_position():
            return w.coordinates(w.node(lambda label: label in ('Play', 'Pause'), ('button',)))
        w.point(10, 100)
        time.sleep(.5)

        def capture(name):
            path = session.profile / (name + '.png')
            x, y = play_position()
            box = tuple(map(int, (x - 13, y - 13, x + 13, y + 13)))
            nx, ny = w.coordinates(w.node('Next', ('button',)))
            next_box = tuple(map(int, (nx - 10, ny - 10, nx + 10, ny + 10)))
            session.capture(path)
            image = Image.open(path).convert('RGB')
            # Next is a light glyph over the dark artwork. Thresholding removes
            # small background changes as the artwork moves.
            next_mask = image.crop(next_box).convert('L').point(lambda value: 255 if value > 160 else 0)
            return image.crop(box), next_mask

        refs = {}
        for state in ('Playing', 'Paused'):
            w.playback(state == 'Playing')
            w.point(10, 100)
            time.sleep(.5)
            refs[state] = capture('reference-' + state)
        if os.environ.get('PP_GLYPH_STREAM'):
            x, y = play_position()
            width, height = Image.open(session.profile / 'reference-Playing.png').size
            left, top = int(x - 24), int(y - 24)
            frames = session.profile / f'glyph-stream-{time.monotonic_ns()}'
            frames.mkdir()
            with session.window_stream() as node:
                with (session.profile / 'glyph-stream.log').open('w') as log:
                    stream = subprocess.Popen([
                        'gst-launch-1.0', '-q', 'pipewiresrc', 'path=' + str(node),
                        '!', 'videoconvert', '!', 'videocrop',
                        f'left={left}', f'top={top}', f'right={width-left-48}',
                        f'bottom={height-top-48}', '!', 'videorate', '!',
                        'video/x-raw,framerate=30/1', '!', 'pngenc', '!',
                        'multifilesink', f'location={frames}/frame-%04d.png',
                    ], env=session.env, stdout=log, stderr=log)
                    try:
                        time.sleep(1)
                        w.point(x, y)
                        for _ in range(20):
                            w.input('down 272')
                            time.sleep(.025)
                            w.input('up 272')
                            time.sleep(.075)
                        time.sleep(.5)
                    finally:
                        stream.terminate()
                        stream.wait(timeout=10)
            print(f'IN-FLIGHT {len(list(frames.glob("frame-*.png")))} frames in {frames}', flush=True)
            return
        errors = []
        next_errors = []
        next_reference = refs['Playing'][1]
        for i in range(30):
            mode = i % 3
            x, y = play_position()
            nx, ny = w.coordinates(w.node('Next', ('button',)))
            if mode == 0:
                w.point(x, y)
                for _ in range(3):
                    w.input('down 272')
                    time.sleep(.025)
                    w.input('up 272')
                    time.sleep(.025)
                w.playback(True)
                w.click_at(nx, ny, hold=.025)
            elif mode == 1:
                w.click_at(x, y, hold=.025)  # Focus play before keyboard activation.
                for _ in range(3):
                    w.input('key 57')  # Space
                    time.sleep(.05)
                w.playback(True)
                w.click_at(nx, ny, hold=.025)  # focus Next
                w.key(28)  # Enter on Next
            else:
                for _ in range(3):
                    w.player_method('PlayPause')
                w.player_method('Next')
            w.point(10, 100)
            time.sleep(.5)  # Exclude the intended 150 ms crossfade.
            status = w.mpris('PlaybackStatus')
            assert status in refs, status
            frame, next_mask = capture(f'frame-{i:02d}-{status}')
            scores = {s: sum(ImageStat.Stat(ImageChops.difference(frame, ref[0])).mean) / 3
                      for s, ref in refs.items()}
            # Matching the expected settled state, rather than merely either
            # icon, also catches stale playback state.
            if scores[status] > 3:
                errors.append((i, mode, status, scores))
            next_pixels = sum(ImageStat.Stat(ImageChops.difference(next_mask, next_reference)).sum) / 255
            if next_pixels > 5:
                next_errors.append((i, next_pixels))
            print(f'frame {i:02d} mode={mode} state={status} mean_diff={scores[status]:.2f} next_pixels={next_pixels:.0f}', flush=True)
        print(f'SETTLED {30} captures, {len(errors)} mismatches: {errors}', flush=True)
        print(f'NEXT {30} captures, {len(next_errors)} mismatches: {next_errors}', flush=True)
        assert not errors and not next_errors, 'Settled glyphs differ from their references'
    finally:
        session.close()


if __name__ == '__main__':
    main()

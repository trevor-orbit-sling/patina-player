"""Take timed frame strips from the private Mutter stream without resampling."""

import statistics
import threading
import time

import gi
from PIL import Image, ImageDraw

gi.require_version("Gst", "1.0")
gi.require_version("GstVideo", "1.0")
from gi.repository import Gst, GstVideo


def monitor_refresh(session):
    result = session.bus.call_sync(
        "org.gnome.Mutter.DisplayConfig",
        "/org/gnome/Mutter/DisplayConfig",
        "org.gnome.Mutter.DisplayConfig",
        "GetCurrentState",
        None,
        None,
        0,
        5000,
        None,
    )
    _, monitors, _, _ = result.unpack()
    rates = {mode[3] for _, modes, _ in monitors for mode in modes if mode[-1].get("is-current")}
    assert len(rates) == 1, rates
    return rates.pop()


def record(session, trigger, tail=0.38):
    """Return actual stream samples, timed against a native input dispatch."""
    Gst.init(None)
    frames = []
    ready = threading.Event()
    with session.window_stream() as node:
        pipeline = Gst.parse_launch(
            f"pipewiresrc path={node} always-copy=true ! videoconvert ! "
            "video/x-raw,format=RGBx ! appsink name=frames emit-signals=true sync=false"
        )
        sink = pipeline.get_by_name("frames")

        def sample(source):
            entry = source.emit("pull-sample")
            info = GstVideo.VideoInfo.new_from_caps(entry.get_caps())
            buffer = entry.get_buffer()
            captured = time.monotonic()
            ok, data = buffer.map(Gst.MapFlags.READ)
            assert ok
            try:
                image = Image.frombytes(
                    "RGB", (info.width, info.height), data.data, "raw", "RGBX", info.stride[0], 1
                )
                frames.append((captured, buffer.pts, image))
            finally:
                buffer.unmap(data)
            ready.set()
            return Gst.FlowReturn.OK

        sink.connect("new-sample", sample)
        pipeline.set_state(Gst.State.PLAYING)
        try:
            assert ready.wait(10), "Mutter delivered no initial frame"
            start = time.monotonic()
            trigger()
            time.sleep(tail)
        finally:
            pipeline.set_state(Gst.State.NULL)
    assert len(frames) > 1, "The capture did not include a frame after input"
    return [(1000 * (t - start), pts, image) for t, pts, image in frames]


def strip(frames, destination, times, box=None):
    """Select frames closest to the indicated milliseconds, then label actual capture times."""
    selected = [min(frames, key=lambda frame: abs(frame[0] - t)) for t in times]
    width = 340
    source = selected[0][2].crop(box) if box else selected[0][2]
    height = max(1, round(source.height * width / source.width))
    board = Image.new("RGB", (width * len(times), height + 24))
    draw = ImageDraw.Draw(board)
    for i, (elapsed, _, frame) in enumerate(selected):
        if box:
            frame = frame.crop(box)
        board.paste(frame.resize((width, height), Image.Resampling.LANCZOS), (width * i, 0))
        draw.text((width * i + 8, height + 5), f"{elapsed:+.1f} ms", fill="white")
    board.save(destination, lossless=True)


def timing(frames, duration, box=None):
    """Report cadence for distinct rendered frames sampled during a transition."""
    unique = []
    previous = None
    for elapsed, pts, image in frames:
        if not 0 <= elapsed <= duration:
            continue
        pixels = (image.crop(box) if box else image).tobytes()
        if pixels != previous:
            unique.append((elapsed, pts))
            previous = pixels
    gaps = [(b[1] - a[1]) / Gst.MSECOND for a, b in zip(unique, unique[1:]) if a[1] < b[1]]
    return {
        "durationMs": duration,
        "distinctFrames": len(unique),
        "medianFrameGapMs": round(statistics.median(gaps), 2) if gaps else None,
        "largestFrameGapMs": round(max(gaps), 2) if gaps else None,
    }

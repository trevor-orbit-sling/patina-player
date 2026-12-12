"""Exercise the listening controls with the loopback library and private MPRIS."""
import time

from interactions import TRACK, prepare_queue, until


def exercise(w, config, replay):
    prepare_queue(w, config, replay=replay)
    w.playback(False)
    w.click("Playback position", ("slider",), fx=0.35)
    w.position_is(2.1)
    w.click("Toggle queue")
    w.node(lambda name: name.startswith("2 tracks up next"))
    w.click(lambda name: name.startswith(TRACK + "2"), ("list item",),
            region=lambda r: r.x > 950, code=273)
    w.click("Remove from queue")
    w.node(lambda name: name.startswith("1 track up next"))
    w.node("Undo")
    w.session.chord(0xFFE3, 0x007A)  # Ctrl+Z with the queue open.
    w.node(lambda name: name.startswith("2 tracks up next"))
    w.absent("Undo")
    assert abs(w.mpris("Position") / 1_000_000 - 2.1) < 0.18
    w.click("Clear queue")
    w.node("The queue is empty")
    w.node("Undo")
    time.sleep(0.25)
    w.screenshot("undo")
    w.click("Undo")
    w.node(lambda name: name.startswith("2 tracks up next"))
    w.playing(TRACK + "1")
    until(lambda: w.mpris("PlaybackStatus") == "Paused", "Undo resumed audio")
    until(lambda: abs(w.mpris("Position") / 1_000_000 - 2.1) < 0.18,
          "Undo lost the position")
    print("PASS remove and clear undo restore order, position and pause", flush=True)

    w.click("Close queue")
    prepare_queue(w, config, size=(900, 600), replay=True)
    w.library_size_is(900, 600)
    for expanded in (False, True):
        if expanded:
            w.click("Open Now Playing")
            w.node("No lyrics yet for this one")
            w.node("Lyrics options")
            w.absent("Lyrics lines")
            w.loop_mode("Track")
        volume = 0.63 if expanded else 0.42
        w.click("Volume", ("slider",), fx=volume)
        until(lambda: abs(w.mpris("Volume") - volume) < 0.04, "Volume did not change")
        percent = w.node(lambda s: s.endswith("%") and s[:-1].isdigit()
                         and abs(int(s[:-1]) - volume * 100) < 4).get_name()
        w.screenshot("volume" if expanded else "compact")
        w.playback(False)
        w.click("Playback position", ("slider",), fx=0.2)
        w.position_is(1.2)
        w.reset_seeks()
        seek = w.node("Playback position", ("slider",))
        w.point(*w.coordinates(seek, fx=0.4))
        w.node("0:02")
        w.button("down")
        try:
            w.point(*w.coordinates(seek, fx=0.78))
            w.node("0:04")
            assert not w.lookup(percent), "Volume feedback remained after focus moved"
            w.screenshot("no-lyrics" if expanded else "compact-seek")
            w.read_seek_signals()
            assert not w.seeks, "Scrub sought before release"
        finally:
            w.button("up")
        w.position_is(6 * 0.78)
        print("PASS volume, timestamp and seek on release at 900×600", expanded, flush=True)

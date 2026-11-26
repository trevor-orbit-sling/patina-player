"""Exercise the native header with Mutter input and sampled window pixels."""

import re
import time
from PIL import Image
from interactions import BUTTON_ROLES, ESC, TAB, until


def glyph_visible(w, box):
    path = w.session.profile / "header-sample.png"
    w.session.capture(path)
    with Image.open(path) as shot:
        low, high = shot.crop(box).convert("L").getextrema()
    return high - low > 50


def expanded(w, mode):
    w.click("Open Now Playing")
    back = w.rect(w.node("Back to library", BUTTON_ROLES))
    box = (back.x + 6, back.y + 6, back.x + back.width - 6, back.y + back.height - 6)
    w.point(330, 20)
    time.sleep(3.4)
    assert glyph_visible(w, box), "Stationary pointer over the header lost the controls"
    for label in ("Back", "Forward", "Jump", "Track 1 of 4 in the queue"):
        assert not w.lookup(label), label
    w.screenshot(f"topbar-{mode}-player-1744x921")
    w.point(380, 130)
    time.sleep(1)
    assert glyph_visible(w, box), "Header hid before its idle interval"
    until(lambda: not glyph_visible(w, box), "Header did not fade after inactivity", 4)
    w.point(410, 130)
    until(lambda: glyph_visible(w, box), "Movement in the player did not reveal the bar")
    time.sleep(3.4)
    assert not glyph_visible(w, box)
    w.key(TAB)
    until(lambda: glyph_visible(w, box), "Keyboard navigation did not reveal the bar")
    w.click("Lyrics options")
    w.node("Close lyrics options")
    time.sleep(3.4)
    assert glyph_visible(w, box), "Header hid behind an open lyrics popover"
    w.key(ESC)
    log = w.session.profile / "native.log"
    with log.open() as trace:
        trace.seek(0, 2)
        w.point(245, 20)
        w.button("down")
        w.move(18, 8)
        w.button("up")
        until(lambda: ".move(" in trace.read(), "Now Playing did not hand off the drag")
        def toggle():
            w.click_at(245, 20, count=2, hold=0.08)
            return until(lambda: re.search(r"xdg_toplevel#\d+\.(set_maximized|unset_maximized)\(", trace.read()),
                         "Double-click did not toggle the native window").group(1)
        assert toggle() != toggle(), "The second double-click did not restore the original state"
    w.click("Toggle queue")
    w.node("Close queue")
    w.click("Close queue")
    w.click("Back to library")
    w.node("Open Now Playing")
    print(f"PASS {mode} Now Playing hover, idle fade, movement, keyboard, popover, queue and collapse", flush=True)


def library(w, mode):
    def sample():
        path = w.session.profile / "tint-sample.png"
        w.session.capture(path)
        with Image.open(path) as shot:
            return shot.getpixel((218, 20))

    w.click(lambda n: n == "Albums" or n.startswith("Albums ·"), ("list item",),
            region=lambda r: r.x < 232)
    w.node("Filter albums", ("entry",))
    back = w.rect(w.node("Back", BUTTON_ROLES))
    assert back.y * 2 + back.height == 40, (back.y, back.height)
    time.sleep(0.3)
    clear = sample()
    w.screenshot(f"topbar-{mode}-library-1744x921")
    w.point(860, 520)
    w.input("wheel 15")
    until(lambda: sample() != clear, "Scrolling the album grid did not tint the header")
    w.screenshot(f"topbar-{mode}-scrolled-1744x921")
    w.input("wheel -120")
    until(lambda: sample() == clear, "Returning to the top did not clear the header")
    print(f"PASS {mode} 40 px library bar and scroll tint in both directions", flush=True)


def exercise(w):
    w.loop_mode("Track")
    for mode, playing in (("Light", False), ("Dark", True)):
        w.click("Settings", ("list item",))
        w.click("Appearance", ("page tab", "tab"))
        w.click(mode)
        w.checked(mode, True)
        w.click("Home", ("list item",))
        w.library_size_is(1744, 921)
        w.playback(playing)
        expanded(w, mode.lower())
        library(w, mode.lower())
        assert w.mpris("PlaybackStatus") == ("Playing" if playing else "Paused")

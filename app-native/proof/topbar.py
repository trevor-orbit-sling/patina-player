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
    name = f"topbar-{mode}-player-1744x921"
    w.screenshot(name)
    with Image.open(w.session.profile / (name + ".png")) as shot:
        xs = (200, 550, 900, 1300, 1500)
        # The local cover varies across the bar and continues through its lower edge.
        low, high = shot.crop((200, 20, 1500, 21)).convert("L").getextrema()
        assert high - low > 10, "Solid strip over the cover"
        for x in xs:
            before = shot.getpixel((x, 39))
            after = shot.getpixel((x, 40))
            assert max(abs(a-b) for a, b in zip(before, after)) < 8, "Divider across the cover"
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


def customise(w, mode, playing):
    def open_editor():
        w.click_at(240, 20, code=273)
        w.node("Close top bar settings")

    def show(label, enabled):
        name = "Show " + label
        w.click(name)
        w.checked(name, enabled)

    # The first tab stop after Close is the visibility switch for History.
    open_editor()
    w.key(TAB)
    w.key(28)
    w.checked("Show Back and forward", False)
    w.key(28)
    w.checked("Show Back and forward", True)
    def row_y(label):
        return w.rect(w.node("Show " + label, BUTTON_ROLES)).y

    w.key(TAB)  # Move History later (earlier is disabled on the first row).
    w.key(28)
    until(lambda: row_y("Back and forward") > row_y("Jump"), "Keyboard move did not reorder history")
    w.session.chord(0xffe1, 0xff09)  # Move History earlier.
    w.key(28)
    until(lambda: row_y("Back and forward") < row_y("Jump"), "Reorder did not keep focus with the item")
    for label in ("Server status", "Now playing pill", "For You", "Settings"):
        show(label, True)
    show("Queue", False)
    show("Jump", False)
    w.key(ESC)
    w.absent("Toggle queue", BUTTON_ROLES)
    w.absent("Jump", BUTTON_ROLES)
    w.session.ctrl_k()
    w.node("Jump search", ("entry",))
    w.key(ESC)
    w.click("Open settings")
    w.click("Customise top bar…")
    show("Queue", True)
    show("Jump", True)
    w.click("Icon", ("radio button",))
    w.click("Move Queue earlier")
    w.screenshot(f"topbar-{mode}-editor-1744x921")
    w.click("Close top bar settings")
    def order_correct():
        jump = w.rect(w.node("Jump", BUTTON_ROLES))
        queue = w.rect(w.node("Toggle queue", BUTTON_ROLES))
        settings = w.rect(w.node("Open settings", BUTTON_ROLES))
        return jump.width <= 40 and jump.x < queue.x < settings.x

    until(order_correct, "Reorder or compact Jump was not applied")
    w.click("Jump")
    w.node("Jump search", ("entry",))
    w.key(ESC)
    w.click("Open For You")
    w.node("Refresh", BUTTON_ROLES)
    w.click(lambda n: n.startswith("Now playing · "), ("button",))
    w.node("Back to library")
    assert not w.lookup("Open settings", BUTTON_ROLES)
    w.click("Back to library")
    w.click("Pause from top bar" if playing else "Play from top bar")
    until(lambda: w.mpris("PlaybackStatus") == ("Paused" if playing else "Playing"),
          "Pill did not change playback")
    w.click("Play from top bar" if playing else "Pause from top bar")
    until(lambda: w.mpris("PlaybackStatus") == ("Playing" if playing else "Paused"),
          "Pill did not restore playback")
    w.click("Toggle queue")
    w.click("Close queue")
    server = w.node(lambda n: " · " in n and not n.startswith("Now playing · "), ("button",),
                    region=lambda r: r.y < 40 and r.width > 40)
    w.click_at(*w.coordinates(server))
    w.node("Sync library", BUTTON_ROLES)
    # Restart the real executable with this proof's existing profile.
    w.player_method("Pause")
    until(lambda: w.mpris("PlaybackStatus") == "Paused", "Pause before restart")
    w.click("close")
    w.app.wait(15)
    w.start()
    until(order_correct, "Custom order and icon Jump did not survive relaunch")
    w.node("Play from top bar", BUTTON_ROLES)
    w.click("Open settings")
    w.click("Customise top bar…")
    w.click("Reset to defaults")
    w.checked("Show Now playing pill", False)
    w.key(ESC)
    w.absent("Open settings", BUTTON_ROLES)
    w.node("Toggle queue")
    assert w.rect(w.node("Jump", BUTTON_ROLES)).width > 150
    w.playback(playing)
    print(f"PASS {mode} keyboard and pointer customisation, all seven items, Jump styles, reorder, real restart and reset", flush=True)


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
        customise(w, mode.lower(), playing)
        assert w.mpris("PlaybackStatus") == ("Playing" if playing else "Paused")

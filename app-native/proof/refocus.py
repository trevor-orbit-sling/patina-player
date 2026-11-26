"""Exercise first clicks across real Wayland window focus changes."""

import math
import os
import re
import signal
import time
from os import SEEK_END

from interactions import POINTER, until

PEER = """
import signal
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk

Gtk.init()
window = Gtk.Window(title="Patina focus fixture", default_width=320,
                    default_height=180, decorated=False)
window.set_child(Gtk.Label(label="Focus fixture"))
GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR1, window.maximize)
window.present()
GLib.MainLoop().run()
"""

ENTER = re.compile(r"wl_pointer#\d+\.enter\(")
MOTION = re.compile(r"wl_pointer#\d+\.motion\(")
FOCUS = re.compile(r"wl_keyboard#\d+\.(enter|leave)\(")
PROTOCOL_BUTTON = re.compile(r"wl_pointer#\d+\.button\(")
PRESS = re.compile(r'event="press" x=([\d.]+) y=([\d.]+)')
MOVE = re.compile(r"xdg_toplevel#\d+\.move\(")
TITLE = "Title bar drag"


class Protocol:
    def __init__(self, path):
        self.path = path
        self.position = None
        self.focused = False
        self.offset = 0

    def read(self):
        with self.path.open() as log:
            log.seek(self.offset)
            lines = log.read()
            self.offset = log.tell()
        for line in lines.splitlines():
            if "wl_pointer#" in line and ".leave(" in line:
                self.position = None
            if match := POINTER.search(line):
                self.position = tuple(map(float, match.groups()))
            if match := FOCUS.search(line):
                self.focused = match[1] == "enter"
        return lines


def alt_tab(w):
    for code, down in [(56, True), (15, True), (15, False)]:
        w.session.remote_call("NotifyKeyboardKeycode", "(ub)", (code, down))
        time.sleep(0.04)
    w.session.remote_call("NotifyKeyboardKeycode", "(ub)", (56, False))


def stage_origin(w, protocol, points):
    """Find the surface origin using stage and surface positions of one motion."""
    w.move(-10000, -10000)
    time.sleep(0.25)
    last = 0, 0
    for point in points:
        protocol.read()
        w.move(point[0] - last[0], point[1] - last[1])
        last = point
        time.sleep(0.15)
        lines = protocol.read()
        if POINTER.search(lines) and protocol.position is not None:
            return tuple(a - b for a, b in zip(point, protocol.position)), point
    raise AssertionError(f"Could not locate {protocol.path.name} on the private monitor")


def titlebar(w):
    """Verify the first content press after handing the pointer to Mutter or refocusing."""
    width, height = map(int, os.environ["PP_HEADLESS_SIZE"].split("x"))
    native = Protocol(w.session.profile / "native.log")
    assert 'event="trace-start"' in native.path.read_text(), "Startup input tracing is missing"
    centre = [(width // 2, height // 2)]
    bar = (245, 23)
    normal_size = w.dimensions()

    def trace_since(offset, end=None):
        with native.path.open("rb") as log:
            log.seek(offset)
            return log.read(-1 if end is None else end - offset).decode(errors="replace")

    def first_sidebar_click(label, offset, name):
        node = w.node(
            lambda label: label == name or label.startswith(name + " · "),
            ("list item",), region=lambda rect: rect.x < 232,
        )
        w.point(*w.coordinates(node))
        native.read()
        first_press = native.offset
        w.button("down")
        w.button("up")
        press = until(
            lambda: next((line for line in trace_since(first_press).splitlines()
                          if PRESS.search(line)), None),
            f"{label}: no Slint press at the sidebar",
        )
        assert re.search(rf" {name}(?: · [^\n]+)? · ActionSurface accepted=true", press), (label, press)
        w.node(f"Filter {name.lower()}", ("entry",))
        grabs = [line for line in trace_since(offset, first_press).splitlines()
                 if 'event="grab"' in line]
        assert any(TITLE in line for line in grabs) and "released" in grabs[-1], (label, grabs)
        assert w.dimensions() == normal_size, f"{label}: unexpected maximise"
        print(f"PASS {label}: {name} received the first press", flush=True)

    def focused(protocol):
        protocol.read()
        return protocol.focused

    def click_to_focus(label, peer_point, absolute, destination):
        w.move(*(a - b for a, b in zip(absolute, peer_point)))

        def over_titlebar():
            native.read()
            return native.position is not None and math.dist(native.position, bar) < 2

        until(over_titlebar, "Pointer did not enter the unfocused title bar")
        assert not focused(native)
        offset = native.offset
        w.button("down")
        w.button("up")
        until(lambda: focused(native), "Title-bar click did not focus Patina")
        first_sidebar_click(label, offset, destination)
        assert not MOVE.search(trace_since(offset)), "Title-bar click-to-focus requested a move"

    for status in ("Playing", "Paused"):
        w.playback(status == "Playing")
        origin, _ = stage_origin(w, native, centre)

        w.point(*bar)
        native.read()
        offset = native.offset
        w.button("down")
        pressed = trace_since(offset)
        w.move(15, 9)
        until(lambda: MOVE.search(trace_since(offset)), "No Wayland move request from title drag")
        w.move(55, 35)
        w.button("up")
        moved_origin, _ = stage_origin(w, native, centre)
        assert math.dist(moved_origin, origin) > 20, "Mutter did not move the window"
        # Report new evidence before asserting who receives the very next press.
        before_content = trace_since(offset)
        release_to_client = bool(re.search(r"wl_pointer#\d+\.button\([^\n]*, 272, 0\)", before_content))
        print(f"TRACE {status}: title drag moved the surface, "
              f"pointer release delivered to client={release_to_client}", flush=True)
        first_sidebar_click(f"{status} after title drag", offset, "Artists")
        assert not MOVE.search(pressed), "A stationary title press started a compositor move"
        if not release_to_client:
            assert any(TITLE in line and 'event="cancel"' in line
                       for line in before_content.splitlines()), before_content
        w.click_at(*bar, count=2, hold=0.08)
        w.library_size_is(width, height)
        w.click_at(*bar, count=2, hold=0.08)
        w.library_size_is(*normal_size)
        moved_origin, _ = stage_origin(w, native, centre)

        peer = w.session.start(["/usr/bin/python3", "-c", PEER], f"titlebar-peer-{status.lower()}")
        other = Protocol(w.session.profile / f"titlebar-peer-{status.lower()}.log")
        try:
            w.session.find("Patina focus fixture", "frame")
            until(lambda: focused(other), "Focus fixture did not take focus")
            _, peer_point = stage_origin(
                w, other, [(x, y) for y in range(80, height, 140)
                           for x in range(80, width, 240)],
            )
            absolute = tuple(a + b for a, b in zip(moved_origin, bar))
            click_to_focus(f"{status} after click-to-focus on title bar", peer_point, absolute, "Albums")

            alt_tab(w)
            until(lambda: focused(other), "Alt+Tab did not focus the fixture")
            stage_origin(w, other, [peer_point])
            click_to_focus(f"{status} after Alt+Tab away and click-to-focus",
                           peer_point, absolute, "Artists")

            peer.send_signal(signal.SIGUSR1)
            until(lambda: f".set_window_geometry(0, 0, {width}, {height})" in other.path.read_text(),
                  "Focus fixture did not maximise")
            alt_tab(w)
            until(lambda: focused(other), "Alt+Tab did not focus the fixture")
            stage_origin(w, other, [absolute])
            assert not focused(native) and native.position is None
            alt_tab(w)
            until(lambda: focused(native), "Alt+Tab did not refocus Patina")
            assert native.position is not None and math.dist(native.position, bar) < 2
            offset = native.offset
            w.button("down")
            w.button("up")
            first_sidebar_click(f"{status} after Alt+Tab and stationary title click", offset, "Albums")
            assert not MOVE.search(trace_since(offset)), "Stationary title click requested a move"
            assert w.mpris("PlaybackStatus") == status
            w.screenshot(f"titlebar-{status.lower()}")
        finally:
            peer.terminate()
            peer.wait(10)
    w.playback(True)


def refocus(w):
    width, height = map(int, os.environ["PP_HEADLESS_SIZE"].split("x"))
    native = Protocol(w.session.profile / "native.log")
    assert 'event="trace-start"' in native.path.read_text(), "Startup input tracing is missing"
    assert w.mpris("PlaybackStatus") == "Playing"

    def sidebar(name):
        return w.node(
            lambda label: label == name or label.startswith(name + " · "),
            ("list item",), region=lambda r: r.x < 232,
        )

    def target(name):
        return w.coordinates(sidebar(name))

    def focused(app):
        app.read()
        return app.focused

    def transfer(app):
        alt_tab(w)
        until(lambda: focused(app), f"Alt+Tab did not focus {app.path.name}")

    def first_click(label, name, expected, return_pointer, motion_expected=None):
        with native.path.open() as log:
            log.seek(0, SEEK_END)
            offset = log.tell()
        return_pointer()
        # Do not call point() here. It can send another motion and mask a stale enter.
        w.button("down", hold=0.11)
        w.button("up")
        w.node(f"Filter {name.lower()}", ("entry",), timeout=4)
        with native.path.open() as log:
            log.seek(offset)
            cut = log.read()
        before_press = PROTOCOL_BUTTON.split(cut, maxsplit=1)[0]
        enter = ENTER.search(before_press)
        assert enter, f"{label}: no Wayland pointer enter before click"
        motions = list(POINTER.finditer(before_press[enter.start():]))
        compositor = tuple(map(float, motions[-1].groups()))
        assert math.dist(compositor, expected) < 2, cut
        if motion_expected is not None:
            assert bool(MOTION.search(before_press[enter.end():])) == motion_expected, cut
        def press():
            with native.path.open() as log:
                log.seek(offset)
                return PRESS.search(log.read())

        delivered = until(press, f"{label}: input trace has no press")
        position = tuple(map(float, delivered.groups()))
        assert math.dist(position, compositor) < 2, (label, compositor, position)
        print(f"PASS {label}: {name}, Wayland {compositor}, Slint {position}", flush=True)

    for state in ("normal", "maximised", "resized"):
        if state == "maximised":
            w.click("maximize")
            w.library_size_is(width, height)
        elif state == "resized":
            w.click("maximize")
            w.library_size_is(1280, 800)
            w.point(1278, 410)
            w.button("down")
            w.move(-160, 0)
            w.button("up")
            w.library_size_is(1120, 800)
            w.click_at(*target("Artists"))
            w.node("Filter artists", ("entry",))
            print("PASS Playing after edge resize: Artists received the first click", flush=True)

        current_size = w.dimensions()
        origin, _ = stage_origin(w, native, [(width // 2, height // 2)])
        w.click_at(*target("Albums"))
        w.node("Filter albums", ("entry",))
        peer = w.session.start(["/usr/bin/python3", "-c", PEER], f"focus-peer-{state}")
        other = Protocol(w.session.profile / f"focus-peer-{state}.log")
        try:
            w.session.find("Patina focus fixture", "frame")
            until(lambda: focused(other), "Second Wayland client did not take keyboard focus")
            # Move a grid around the private stage until we are inside the peer.
            _, peer_point = stage_origin(
                w, other, [(x, y) for y in range(80, height, 140)
                           for x in range(80, width, 240)],
            )
            w.button("down")
            w.button("up")
            assert focused(other) and not focused(native)

            goal = target("Artists")
            absolute = tuple(a + b for a, b in zip(origin, goal))
            delta = tuple(a - b for a, b in zip(absolute, peer_point))
            first_click(f"{state} pointer enter", "Artists", goal,
                        lambda: w.input(f"move {delta[0]} {delta[1]}"))
            until(lambda: focused(native), "Pointer click did not focus Patina")

            # A maximised peer covers both sidebar targets. Alt+Tab can then
            # reveal Patina beneath a stationary pointer at a new coordinate.
            peer.send_signal(signal.SIGUSR1)
            until(lambda: f".set_window_geometry(0, 0, {width}, {height})" in other.path.read_text(),
                  "Focus fixture did not maximise")
            transfer(other)
            goal = target("Albums")
            w.move(goal[0] - absolute[0] + origin[0], goal[1] - absolute[1] + origin[1])
            assert not focused(native) and native.position is None
            first_click(f"{state} Alt+Tab stationary", "Albums", goal,
                        lambda: alt_tab(w), motion_expected=False)
            assert focused(native)

            transfer(other)
            goal = target("Artists")
            previous = target("Albums")
            w.move(goal[0] - previous[0] - 12, goal[1] - previous[1])

            def return_with_motion():
                transfer(native)
                w.move(12, 0)

            first_click(f"{state} Alt+Tab then motion", "Artists", goal,
                        return_with_motion, motion_expected=True)
            assert w.mpris("PlaybackStatus") == "Playing"
            w.screenshot(f"refocus-{state}")

            w.playback(False)
            previous = target("Artists")
            w.point(*previous)
            transfer(other)
            goal = target("Albums")
            w.move(goal[0] - previous[0], goal[1] - previous[1])
            first_click(f"{state} paused Alt+Tab stationary", "Albums", goal,
                        lambda: alt_tab(w), motion_expected=False)
            assert w.mpris("PlaybackStatus") == "Paused"
            assert w.dimensions() == current_size
            w.playback(True)
        finally:
            peer.terminate()
            peer.wait(10)

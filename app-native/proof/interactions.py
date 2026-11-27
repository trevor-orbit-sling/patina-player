#!/usr/bin/python3
"""Drive the native window with Mutter's virtual seat and read back app state."""

import argparse
import ast
import base64
import json
import hashlib
import os
import re
import sqlite3
import shutil
import subprocess
import time
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

from session import Atspi, GLib, ROOT, WORK, Session

BUTTON_ROLES = (
    "button",
    "toggle button",
    "list item",
    "radio button",
    "page tab",
    "check box",
    "switch",
)
POINTER = re.compile(
    r"wl_pointer#\d+\.(?:enter\(\d+, wl_surface#\d+, |motion\(\d+, )([\d.]+), ([\d.]+)\)"
)
GEOMETRY = re.compile(r"xdg_surface#\d+\.set_window_geometry\(0, 0, (\d+), (\d+)\)")
TRACK = "Continuous Sine Part "
LONG_TRACK = "Shared Voices"
SERVER = "http://127.0.0.1:4533"
MPRIS_NAME = "org.mpris.MediaPlayer2.PatinaPlayer"
MPRIS_PATH = "/org/mpris/MediaPlayer2"
MPRIS_PLAYER = "org.mpris.MediaPlayer2.Player"
ESC = 1
ENTER = 28
TAB = 15
DOWN = 108
LYRIC_LAYOUTS = ("Lyrics left", "Over colour", "Under cover")


def until(predicate, description, timeout=10):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            value = predicate()
            if value:
                return value
        except GLib.Error:
            pass  # A virtual row or the popup may be replaced during the read.
        time.sleep(0.08)
    raise AssertionError(description)


class Walk:
    def __init__(self, session, binary):
        self.session = session
        self.binary = binary
        self.app = None
        with (session.profile / "input.log").open("w") as log:
            self.pointer = subprocess.Popen(
                ["/usr/bin/python3", ROOT / "app/proof/tools/mutter_input.py"],
                env=session.env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=log,
                text=True,
            )
        session.processes.append(self.pointer)
        assert self.pointer.stdout.readline().strip() == "ok"
        self.trace = None
        self.position = None
        self.size = None
        self.popup_origin = None
        self.seeks = []
        session.bus.signal_subscribe(
            MPRIS_NAME, MPRIS_PLAYER, "Seeked", MPRIS_PATH, None, 0,
            lambda _bus, _sender, _path, _iface, _signal, args: self.seeks.append(args.unpack()[0] / 1_000_000),
        )

    def start(self, binary=None, log="native"):
        if self.trace:
            self.trace.close()
        self.session.env["WAYLAND_DEBUG"] = "1"
        self.session.env["PATINA_BUTTON_LAYOUT"] = ":minimize,maximize,close"
        self.app = self.session.start([binary or self.binary], log)
        self.trace = (self.session.profile / f"{log}.log").open()
        self.size = None
        self.popup_origin = None
        self.session.find("Patina Player", "frame", timeout=45)
        self.input("shift")
        self.calibrate()

    def input(self, command):
        self.pointer.stdin.write(command + "\n")
        self.pointer.stdin.flush()
        assert self.pointer.stdout.readline().strip() == "ok", command

    def move(self, dx, dy):
        self.input(f"move {dx} {dy}")
        time.sleep(0.075)
        self.read_trace()
        return self.position

    def read_trace(self):
        for line in self.trace:
            if re.search(r"wl_pointer#\d+\.leave\(", line):
                self.position = None
            if match := POINTER.search(line):
                self.position = tuple(map(float, match.groups()))
            if match := GEOMETRY.search(line):
                self.size = tuple(map(int, match.groups()))

    def calibrate(self):
        self.position = None
        self.move(-10000, -10000)
        for row in range(14):
            for _ in range(16):
                if self.move(128 if row % 2 == 0 else -128, 0):
                    return
            if self.move(0, 88):
                return
        raise AssertionError("Could not locate the private Wayland window")

    def point(self, x, y):
        self.move(0, 0)
        if not self.position:
            self.calibrate()
        for _ in range(8):
            if abs(self.position[0] - x) < 2 and abs(self.position[1] - y) < 2:
                return
            before = self.position
            self.move(x - before[0], y - before[1])
            # Mutter acknowledges injection before the client logs the motion.
            # Wait for delivery before computing another relative displacement.
            deadline = time.monotonic() + 2
            while self.position == before and time.monotonic() < deadline:
                time.sleep(0.025)
                self.read_trace()
            if self.position is None:
                self.calibrate()
        raise AssertionError(f"Pointer at {self.position}, expected {(x, y)}")

    def button(self, command, code=272, hold=0.11):
        if command == "down":
            self.reset_seeks()
        self.input(f"{command} {code}")
        time.sleep(hold if command == "down" else 0.055)

    def click_at(self, x, y, code=272, count=1, hold=0.11):
        self.point(x, y)
        for _ in range(count):
            self.button("down", code, hold)
            self.button("up", code)
        time.sleep(0.14)

    def drag_at(self, start, end):
        self.point(*start)
        self.button("down")
        try:
            for step in range(1, 8):
                self.point(*(a + (b - a) * step / 7 for a, b in zip(start, end)))
        finally:
            self.button("up")

    def key(self, code):
        self.reset_seeks()
        self.input(f"key {code}")
        time.sleep(0.15)

    def lookup(self, name, roles=(), region=None):
        pred = name if callable(name) else lambda label: label == name
        for label, role, node in self.session.nodes():
            if not pred(label) or (roles and role not in roles):
                continue
            if region:
                try:
                    rect = self.rect(node)
                except (GLib.Error, AttributeError):
                    # A virtual delegate can leave the AT-SPI tree between
                    # the name query and the component geometry query.
                    continue
                if not region(rect):
                    continue
            return node
        return None

    def node(self, name, roles=(), region=None, timeout=10):
        return until(
            lambda: self.lookup(name, roles, region),
            f"Missing {name!r} {roles}; inspect {self.session.profile}",
            timeout,
        )

    def absent(self, name, roles=()):
        until(lambda: not self.lookup(name, roles), f"{name!r} stayed open")

    @staticmethod
    def rect(node):
        return node.get_component_iface().get_extents(1)  # Window coordinates

    def click(self, name, roles=BUTTON_ROLES, region=None, fx=0.5, fy=0.5, popup_local=False, **kwargs):
        def target():
            node = self.lookup(name, roles, region)
            if node is None:
                return None
            try:
                label = node.get_name()
                if not label or not node.get_state_set().contains(Atspi.StateType.ENABLED):
                    return None
                return label, self.coordinates(node, fx, fy, popup_local=popup_local)
            except (GLib.Error, AttributeError):
                return None

        label, (x, y) = until(target, f"Missing available pointer target {name!r} {roles}")
        self.click_at(x, y, **kwargs)
        return label

    def coordinates(self, node, fx=0.5, fy=0.5, *, popup_local=False):
        parent = node.get_parent()
        while parent and parent.get_role_name() != "frame":
            parent = parent.get_parent()
        in_popup = parent is not None and not parent.get_name()
        if in_popup:
            def positioned():
                frame = self.rect(parent)
                if frame.x or frame.y:
                    self.popup_origin = (parent, frame.x, frame.y)
                # Reactive updates can switch to popup-local coordinates.
                # Only reuse an origin observed for this exact frame.
                if self.popup_origin and self.popup_origin[0] == parent:
                    return frame, self.popup_origin[1:]

            frame, origin = until(positioned, "Popup item has not been positioned")

        rect = self.rect(node)
        width, height = self.dimensions()
        x, y = rect.x + rect.width * fx, rect.y + rect.height * fy
        if in_popup and 0 <= x < frame.width and 0 <= y < frame.height:
            if popup_local or (frame.x, frame.y) == (0, 0) or not (
                frame.x <= x < frame.x + frame.width and frame.y <= y < frame.y + frame.height
            ):
                x, y = x + origin[0], y + origin[1]
        assert rect.width and rect.height and 0 <= x < width and 0 <= y < height, (
            node.get_name(),
            (x, y),
            (width, height),
        )
        return x, y

    def dimensions(self):
        self.read_trace()
        return self.size

    def library_size_is(self, width, height):
        # Wayland reports the resize before AT-SPI publishes the new layout.
        # The bottom sidebar row gives both surfaces a common geometry check.
        settings = lambda r: r.x < 232 and height - 135 < r.y < height - 72
        until(lambda: self.dimensions() == (width, height)
              and self.lookup("Settings", ("list item",), settings),
              f"Library did not settle at {width}×{height}")

    def fill(self, name, value):
        self.click(name, ("entry", "password text"))
        self.session.chord(0xFFE3, ord("a"))
        self.session.type(value)

    def checked(self, name, expected, roles=BUTTON_ROLES, region=None):
        def selected():
            states = self.node(name, roles, region).get_state_set()
            return states.contains(Atspi.StateType.CHECKED) or states.contains(
                Atspi.StateType.PRESSED
            )

        until(
            lambda: selected() == expected,
            f"{name!r} checked state did not become {expected}",
        )

    def screenshot(self, name):
        destination = self.session.profile / f"{name}.png"
        self.session.capture(destination)
        width, height = self.dimensions()
        with Image.open(destination) as shot:
            cropped = shot.crop((0, 0, width, height))
        cropped.save(destination)
        print(f"Screenshot {destination.relative_to(ROOT)}", flush=True)

    def mpris(self, name):
        return self.session.bus.call_sync(
            MPRIS_NAME,
            MPRIS_PATH,
            "org.freedesktop.DBus.Properties",
            "Get",
            GLib.Variant("(ss)", (MPRIS_PLAYER, name)),
            None,
            0,
            3000,
            None,
        ).unpack()[0]

    def player_method(self, name):
        self.session.bus.call_sync(
            MPRIS_NAME, MPRIS_PATH, MPRIS_PLAYER, name, None, None, 0, 3000, None,
        )

    def read_seek_signals(self):
        context = GLib.MainContext.default()
        while context.pending():
            context.iteration(False)

    def reset_seeks(self):
        self.read_seek_signals()
        self.seeks.clear()

    def position_is(self, seconds):
        def seeked():
            self.read_seek_signals()
            return any(abs(value - seconds) < 0.18 for value in self.seeks)

        until(seeked, f"No MPRIS Seeked signal at {seconds:.2f}s")
        # The real clock keeps running after the release. Allow the time
        # spent delivering the click and reading the first MPRIS update.
        playing = self.mpris("PlaybackStatus") == "Playing"
        until(
            lambda: -0.18 < self.mpris("Position") / 1_000_000 - seconds < (0.65 if playing else 0.18),
            f"Player position did not reach {seconds:.2f}s (was {self.mpris('Position') / 1_000_000:.2f}s)",
        )

    def playing(self, title):
        until(
            lambda: self.mpris("Metadata").get("xesam:title") == title,
            f"Current track did not become {title}",
        )

    def playback(self, playing):
        expected = "Playing" if playing else "Paused"
        if self.mpris("PlaybackStatus") != expected:
            self.click("Play" if playing else "Pause")
        until(lambda: self.mpris("PlaybackStatus") == expected, f"Playback did not become {expected}")

    def play_track(self, title):
        self.session.ctrl_k()
        self.fill("Jump search", title)
        self.click("Tracks 1", ("radio button",))
        self.node(lambda n: n.startswith(title + " · Track · "), ("list item",))
        self.session.chord(0xFFE1, 0xFF0D)  # Shift+Enter plays the selected track.
        self.absent("Jump search", ("entry",))
        self.playing(title)
        self.playback(True)
        position = self.mpris("Position")
        until(lambda: self.mpris("Position") > position + 100_000, f"{title} never started advancing")

    def loop_mode(self, mode):
        self.session.bus.call_sync(
            MPRIS_NAME, MPRIS_PATH,
            "org.freedesktop.DBus.Properties", "Set",
            GLib.Variant("(ssv)", (MPRIS_PLAYER, "LoopStatus", GLib.Variant("s", mode))),
            None, 0, 3000, None,
        )
        until(lambda: self.mpris("LoopStatus") == mode, f"Repeat did not become {mode}")


def onboard(w):
    w.click("Connect a server")
    w.fill("Server address", SERVER)
    w.fill("Username", "admin")
    w.fill("Password or API key", "patina-dev-only")
    w.click("Allow plain HTTP", ("check box",))
    w.click("Test connection")
    w.node(lambda n: "extensions" in n)
    w.click("Connect")
    w.click(lambda n: n.startswith("Continue"))
    w.click("Open Home")
    print("Onboarding pointer flow reached Home", flush=True)


def prepare_queue(w, config, size=(1280, 800), check_migration=False, replay=False, long_first=False, topbar_art=False):
    mirror = config / "library.sqlite"

    def sine_ids():
        with sqlite3.connect(mirror) as db:
            rows = db.execute(
                "SELECT id FROM items WHERE kind='track' AND title LIKE ? ORDER BY title",
                (TRACK + "%",),
            ).fetchall()
            return [row[0] for row in rows] if len(rows) == 3 else None

    def mirror_complete():
        if replay:
            with sqlite3.connect(mirror) as db:
                if db.execute("SELECT count(*) FROM items WHERE kind='track'").fetchone()[0] >= 100_000:
                    return True
        return "library sync complete" in (w.session.profile / "native.log").read_text(errors="replace")

    until(mirror_complete, "Navidrome fixture sync did not finish", timeout=480)
    ids = until(sine_ids, "The Sine Suite fixture is missing")
    # This restart seeds a private fixture. The title-bar proof exercises close
    # separately, after the compositor and accessibility tree have settled.
    w.app.terminate()
    w.app.wait(15)
    # Give the local Sine Suite cover art at album size only. Track rows must
    # resolve their album fallback and downsample it through the real cache.
    with sqlite3.connect(mirror) as db:
        server, album = db.execute("SELECT server,parent FROM items WHERE id=? AND kind='track'", (ids[0],)).fetchone()
        db.execute("UPDATE items SET cover=? WHERE server=? AND kind='album' AND id=?",
                   ("proof-row-cover", server, album))
        if long_first:
            long_id, duration = db.execute(
                "SELECT id,json_extract(data,'$.duration') FROM items WHERE kind='track' AND title=?",
                (LONG_TRACK,),
            ).fetchone()
            assert duration >= 180, "Refresh the long Shared Voices dev fixture"
            ids.insert(0, long_id)
            if topbar_art:
                db.execute("UPDATE items SET cover=? WHERE server=? AND kind='track' AND id=?",
                           ("proof-topbar", server, long_id))
    covers = config / "cache/covers"
    covers.mkdir(parents=True, exist_ok=True)
    key = hashlib.sha256(b"thumbnail-v1" + server.encode() + (256).to_bytes(4, "big") + b"proof-row-cover").hexdigest()
    (covers / key).write_bytes((ROOT / "app/src/lib/api/mock/covers/plantasia.png").read_bytes())
    if topbar_art:
        for edge in (48, 96, 256, 1024):
            key = hashlib.sha256(b"thumbnail-v1" + server.encode() + edge.to_bytes(4, "big") + b"proof-topbar").hexdigest()
            (covers / key).write_bytes((ROOT / "app/src/lib/api/mock/covers/plantasia.png").read_bytes())
    path = config / "views.json"
    views = json.loads(path.read_text()) if path.exists() else {}
    if topbar_art:
        views.pop("native.topBar", None)
    views["session.queue"] = {"ids": ids, "index": 0, "positionSecs": 0}
    if check_migration:
        # Exercise startup migration on the isolated account and keep unrelated fields.
        views.setdefault("ui", {}).setdefault("lyrics", {}).update(
            layout="immersive", fullList=False, proof=True
        )
    path.write_text(json.dumps(views))
    prefs_path = config / "prefs.json"
    prefs = json.loads(prefs_path.read_text()) if prefs_path.exists() else {}
    prefs["restoreQueue"] = True
    prefs_path.write_text(json.dumps(prefs))
    config.joinpath("window.json").write_text(
        json.dumps(
            dict(
                width=size[0],
                height=size[1],
                maximised=False,
                x=None,
                y=None,
                sidebar_width=232,
                queue_width=320,
            )
        )
    )
    w.start()
    w.playing(LONG_TRACK if long_first else TRACK + "1")
    if check_migration:
        until(
            lambda: (
                json.loads(path.read_text())["ui"]["lyrics"]
                == {"layout": "over-colour", "proof": True}
            ),
            "Legacy lyric layout was not migrated in place",
        )
        print(
            "PASS legacy immersive preference migrated in the saved profile", flush=True
        )


def playback_clicks(w, playing):
    from input_fuzz import sidebar

    status = "Playing" if playing else "Paused"
    title = w.mpris("Metadata")["xesam:title"]
    assert w.mpris("PlaybackStatus") == status
    log = w.session.profile / "state/patina-player/logs/patina.log"
    with log.open() as trace:
        trace.seek(0, os.SEEK_END)
        sidebar(w, "Albums")
        w.click("Grid", ("radio button",))
        w.fill("Filter albums", "The Sine Suite")
        for hold in (0.08, 0.11, 0.15):
            w.node("1 album")
            w.click(lambda n: n.startswith("The Sine Suite · "), region=lambda r: r.x >= 232, fy=0.3, hold=hold)
            w.node("Play album")
            if hold != 0.15:
                w.click("Back")
                w.fill("Filter albums", "The Sine Suite")
        row = lambda n: n.startswith(TRACK + "2 ·")
        w.click(row, ("list item",), fx=0.2, hold=0.15)
        until(lambda: w.node(row, ("list item",)).get_state_set().contains(Atspi.StateType.SELECTED),
              "Single click did not select the track row")
        w.click("Mute")
        until(lambda: w.lookup("Unmute"), "Mute did not take effect")
        w.click("Unmute")
        until(lambda: w.lookup("Mute"), "Unmute did not take effect")
        w.click("Open Now Playing", hold=0.13)
        w.click("Lyrics options", hold=0.15)
        w.node("Close lyrics options")
        w.screenshot("playback-clicks-" + status.lower())
        w.click("Close lyrics options")
        w.absent("Close lyrics options")
        w.click("Back to library")
        sidebar(w, "Settings")
        w.click("General", ("page tab", "tab"))
        w.node("Pick up where you stopped")
        w.point(*w.coordinates(w.node("Now Playing", ("page tab", "tab"))))
        w.button("down", hold=0.08)
        try:
            # History swaps the settings panel while the shared tab stays put.
            w.session.chord(0xFFE9, 0xFF51)  # Alt+Left
            w.node("Theme mode")
        finally:
            w.button("up")
        w.node("Now Playing progress style")
        sidebar(w, "Home")
        w.node("Recently added")
        assert w.mpris("PlaybackStatus") == status
        assert w.mpris("Metadata")["xesam:title"] == title
        logged = trace.read()
        assert "state=Buffering" not in logged and 'event="playback-seek"' not in logged, "A non-seek click restarted playback"
        for target in ("Open Now Playing", "Lyrics options", "Close lyrics options", "Back to library"):
            assert re.search(rf'{target} · ActionSurface accepted=true +event="click"', logged), target
    print(f"PASS {status}: sidebar, album tile, track row, transport, Now Playing, lyrics cog, settings; track unchanged", flush=True)


def playback_regression(w, config, replay):
    prepare_queue(w, config, replay=replay)
    w.playback(True)
    w.click("Mute")
    w.click("Unmute")
    w.play_track(LONG_TRACK)
    assert w.mpris("Metadata")["mpris:length"] >= 180_000_000, "Refresh the long Shared Voices dev fixture"
    trace = w.session.profile / "native.log"
    assert 'event="trace-start"' in trace.read_text(), "PATINA_DEBUG_INPUT=1 did not enable logging"
    playback_clicks(w, True)
    w.playback(False)
    playback_clicks(w, False)


def now_playing(w, baseline=False):
    w.click("Open Now Playing")
    w.node("Back to library")
    until(
        lambda: w.rect(w.node("Playback position", ("slider",))).height > 32,
        "No waveform arrived",
    )
    w.screenshot("now-playing")
    failures = []

    def check(label, action):
        try:
            action()
        except (AssertionError, RuntimeError) as error:
            if not baseline:
                raise
            failures.append(label)
            print(f"FAIL {label}: {error}", flush=True)
        else:
            print(f"PASS {label}", flush=True)

    def seek(fraction):
        w.click("Playback position", ("slider",), fx=fraction, fy=0.2)
        w.position_is(6 * fraction)

    def drag():
        node = w.node("Playback position", ("slider",))
        w.drag_at(w.coordinates(node, 0.28, 0.25), w.coordinates(node, 0.73, 0.45))
        w.position_is(6 * 0.73)
        w.key(105)  # Left decreases five seconds from the engine's actual position.
        w.position_is(0)

    check("waveform click", lambda: seek(0.42))
    check("waveform drag and keyboard seek", drag)

    def transport():
        w.playback(True)
        w.playback(False)
        w.playback(True)
        w.click("Next")
        w.playing(TRACK + "2")
        w.click("Previous")
        w.playing(TRACK + "1")
        w.click("Shuffle")
        until(lambda: w.mpris("Shuffle"), "Shuffle remained off")
        w.click("Shuffle")
        until(lambda: not w.mpris("Shuffle"), "Shuffle remained on")
        for mode in ("None", "Playlist", "Track"):
            w.click("Repeat")
            until(
                lambda: w.mpris("LoopStatus") == mode, f"Repeat did not become {mode}"
            )

    check("play, pause, next, previous, shuffle and repeat", transport)

    def tools():
        w.click("Mute")
        w.click("Unmute")
        w.click("Volume", ("slider",), fx=0.45)
        until(
            lambda: abs(w.mpris("Volume") - 0.45) < 0.03,
            "Volume slider did not change the player volume",
        )
        w.input("wheel -1")
        until(
            lambda: abs(w.mpris("Volume") - 0.45) > 0.035,
            "Volume wheel did not change the player volume",
        )
        w.click("Add to favourites")
        w.click("Remove from favourites")
        w.node("Add to favourites")
        spectrum = w.lookup("Turn spectrum off") or w.lookup("Turn spectrum on")
        if spectrum:
            label = spectrum.get_name()
            other = "Turn spectrum on" if label.endswith("off") else "Turn spectrum off"
            w.click(label)
            w.click(other)
            w.node(label)

    check("mute, volume, favourite and spectrum", tools)

    def popups():
        def quality(n):
            return n.startswith("Stream quality:")

        w.click(quality)
        w.node("Stream quality")
        w.screenshot("quality")
        w.key(ESC)
        w.absent("Stream quality")
        w.node("Back to library")
        if not baseline:
            w.click(quality)
            w.click("Close stream quality")
            w.absent("Stream quality")
            w.click(quality)
            # The format probe refreshes this lower button's AT-SPI node.
            # AccessKit can return its popup-local centre inside both boxes.
            w.click("From the next song", popup_local=True)
            w.absent("Stream quality")
        w.click(quality)
        w.click_at(300, 100)
        w.absent("Stream quality")
        for credit, action in (
            ("The Sine Suite", "Open album"),
            ("Patina Test Ensemble", "Open artist"),
        ):
            w.click("About " + credit)
            w.node(action)
            if baseline:
                w.key(ESC)
            else:
                w.click("Close information")
            w.absent(action)

    check("quality and credits, Escape and outside dismissal", popups)

    if not baseline:
        w.node("No lyrics yet for this one")
        w.node("Lyrics options")
        print("PASS empty lyrics keep the lyrics layout", flush=True)

    def collapse():
        if not w.lookup("Back to library"):
            w.click("Open Now Playing")
        w.click("Back to library")
        w.node("Open Now Playing")
        w.click("Open Now Playing")
        w.node("Back to library")
        w.key(ESC)
        w.node("Open Now Playing")

    check("collapse button and Escape", collapse)
    return failures


def now_playing_edges(w, baseline):
    w.click("Open Now Playing")
    seek = w.node("Playback position", ("slider",))
    slider_before = w.rect(seek)
    until(
        lambda: w.rect(w.node("Playback position", ("slider",))).height > 32,
        "No waveform arrived",
    )
    assert slider_before.height > 32 or baseline, (
        "The progress target changed size when peaks arrived"
    )
    w.click("Toggle queue")
    w.node("Close queue")
    time.sleep(0.3)
    w.screenshot("now-playing-queue")
    w.click("Playback position", ("slider",), fx=0.82)
    try:
        w.position_is(6 * 0.82)
    except AssertionError as error:
        if not baseline:
            raise
        print(f"FAIL seek while queue is open: {error}", flush=True)
    else:
        print("PASS seek while queue is open", flush=True)
    w.click("Back to library")
    w.node("Open Now Playing")
    w.click("Close queue")
    w.absent("Close queue")
    w.click("Open Now Playing")
    w.click(lambda n: n.startswith("Stream quality:"))
    w.node("Stream quality")
    w.click("Back to library")
    w.absent("Stream quality")
    if w.lookup("Back to library"):
        if baseline:
            print("FAIL collapse press consumed by the open quality popup", flush=True)
        w.click("Back to library")
    w.node("Open Now Playing")


def next_pointer(w):
    """Real press/release sequences, including queue model turnover during a press."""
    row = lambda label: label.startswith("Next up · ")
    for target in (row, "Next"):
        for gesture in ("click", "drag off", "double-click", "replace during press", "remove during press"):
            w.click("Open Now Playing")
            # Keep natural rollover from choosing a different test track.
            w.playback(True)
            w.click("Playback position", ("slider",), fx=0)
            for _ in range(3):
                if w.mpris("Metadata").get("xesam:title") == TRACK + "1":
                    break
                w.click("Previous")
            w.playing(TRACK + "1")
            if gesture == "remove during press":
                w.click("Next")
                w.playing(TRACK + "2")
            node = w.node(target, BUTTON_ROLES)
            start = w.coordinates(node)
            if gesture == "drag off":
                w.drag_at(start, (start[0], start[1] - w.rect(node).height - 18))
                w.playing(TRACK + "1")
            elif gesture.endswith("during press"):
                w.point(*start)
                w.button("down")
                try:
                    w.player_method("Next")
                    expected = TRACK + ("2" if gesture.startswith("replace") else "3")
                    w.playing(expected)
                    time.sleep(0.25)
                finally:
                    w.button("up")
                time.sleep(0.25)
                assert w.mpris("Metadata").get("xesam:title") == expected, (
                    "Released a press against a different track", gesture, expected,
                    w.mpris("Metadata").get("xesam:title"),
                )
            else:
                w.click_at(*start, count=2 if gesture == "double-click" else 1)
                until(lambda: w.mpris("Metadata").get("xesam:title") != TRACK + "1",
                      "Next control did not advance")
            # The queue ID arrives before the replacement track has a running
            # clock. Let the new deck settle before reading its button bounds.
            until(lambda: w.mpris("PlaybackStatus") == "Playing" and w.mpris("Position") >= 120_000,
                  "The next track did not settle before testing Pause")
            w.playback(False)
            w.playback(True)
            w.click("Playback position", ("slider",), fx=0.4)
            w.position_is(2.4)
            w.click("Back to library")
            w.click(lambda label: label.startswith("Albums · "), ("list item",))
            w.node("Filter albums", ("entry",))
            print(f"PASS {'Next up' if target == row else 'Next'} {gesture}: playback, seek, collapse, sidebar", flush=True)

    # The removal case ends on the third track. Restore the first before the
    # next phase and seek to the start so Previous changes tracks.
    w.click("Open Now Playing")
    w.click("Playback position", ("slider",), fx=0)
    for _ in range(3):
        if w.mpris("Metadata").get("xesam:title") == TRACK + "1":
            break
        w.click("Previous")
        w.click("Playback position", ("slider",), fx=0)
    w.playing(TRACK + "1")
    w.click("Back to library")
    w.click("Home", ("list item",))


def credit_exits(w):
    row = lambda n: n.startswith(TRACK + "2 ·")
    for credit, action, detail in (("The Sine Suite", "Open album", "Play album"),
                                   ("Patina Test Ensemble", "Open artist", "Play all")):
        w.click("Open Now Playing")
        w.click("About " + credit)
        w.node("Close information")
        w.absent("Loading information…")
        w.click(action)
        w.absent("Close information")
        w.node(detail)
        w.click(row, ("list item",), fx=0.18)
        until(lambda: w.node(row, ("list item",)).get_state_set().contains(Atspi.StateType.SELECTED),
              "First track-row click after " + action + " failed")
        # Move off the row before photographing it. A delayed tooltip may
        # otherwise cover the thumbnail while the compositor starts the capture.
        w.point(430, 620)
        w.screenshot("album-pointer" if action == "Open album" else "artist-pointer")
        selection = w.rect(w.node(row, ("list item",)))
        w.key(108)  # Down, actual keyboard navigation should paint its ring.
        w.key(103)  # Up, same selected row for the visual comparison.
        if action == "Open album":
            w.screenshot("album-keyboard")
            profile = w.session.profile
            with Image.open(profile / "album-pointer.png") as pointer, Image.open(profile / "album-keyboard.png") as keyboard:
                # Both images select the same row. Keyboard focus adds a long
                # horizontal stroke at its perimeter, well away from the title.
                x, y = selection.x + 20, selection.y
                edge = (x, y - 5, x + selection.width // 2, y + 3)
                diff = ImageChops.difference(pointer.crop(edge).convert("RGB"), keyboard.crop(edge).convert("RGB"))
                assert max(ImageStat.Stat(diff).rms) > 20, "No keyboard-only focus ring"
                title = w.rect(w.node("Title", ("button",)))
                left, top = title.x + 8, selection.y + (selection.height - 24) // 2
                thumb = pointer.crop((left + 4, top + 4, left + 20, top + 20)).convert("RGB")
                art = Image.open(ROOT / "app/src/lib/api/mock/covers/plantasia.png").convert("RGB")
                expected = art.resize((24, 24)).crop((4, 4, 20, 20))
                assert max(ImageStat.Stat(ImageChops.difference(thumb, expected)).mean) < 28, "Row thumbnail does not match cached album artwork"
        w.click(row, ("list item",), code=273, fx=0.18)
        w.node("Play now", ("button",))
        w.key(ESC)
        w.click(row, ("list item",), count=2, fx=0.18)
        w.playing(TRACK + "2")
        print(f"PASS {action}: first click selects, arrows, row menu and double-click plays", flush=True)
        # Restore known disc order. Artist "Play all" uses the artist's order,
        # which can differ even when it contains exactly the same tracks.
        if action == "Open artist":
            w.click(lambda name: name.startswith("The Sine Suite · "), fy=0.35)
        w.click("Play album")
        w.playing(TRACK + "1")
        w.click("Home", ("list item",))


def now_playing_exit(w):
    """Verify the first real click after returning to the library."""

    def sidebar(name):
        w.click(
            lambda label: label == name or label.startswith(name + " · "),
            ("list item",),
            region=lambda rect: rect.x < 232,
        )

    def open_player(keyboard):
        if keyboard:
            w.session.chord(0xFFE3, ord("n"))
        else:
            w.click("Open Now Playing")
        w.node("Back to library")

    def quality():
        w.click(lambda label: label.startswith("Stream quality:"))
        w.node("Stream quality")

    def check_library():
        w.node("Open Now Playing")
        sidebar("Albums")
        w.node("Filter albums", ("entry",))
        w.fill("Filter albums", "The Sine Suite")
        w.click(
            lambda label: (
                label == "The Sine Suite" or label.startswith("The Sine Suite · ")
            ),
            ("button", "list item"),
            region=lambda rect: rect.x >= 232,
            fy=0.3,
        )
        w.node("Play album", BUTTON_ROLES)
        row = lambda n: n.startswith(TRACK + "2 ·")
        w.click(row, ("list item",), fx=0.18)
        until(lambda: w.node(row, ("list item",)).get_state_set().contains(Atspi.StateType.SELECTED),
              "Album row did not select after Now Playing exit")
        w.click("Playback position", ("slider",), fx=0.32)
        w.position_is(6 * 0.32)
        sidebar("Settings")
        w.node("Theme mode")
        sidebar("Home")
        w.node("Recently added")

    open_player(False)
    w.node("No lyrics yet for this one")
    quality()
    w.click("Close stream quality")
    w.click("Playback position", ("slider",), fx=0.68)
    w.position_is(6 * 0.68)
    w.click("Back to library")
    check_library()
    print("PASS first library clicks after pointer entry and collapse", flush=True)

    open_player(True)
    w.click("About The Sine Suite")
    w.node("Open album", ("button",))
    w.key(ESC)
    w.absent("Open album", ("button",))
    w.key(ESC)
    check_library()
    print("PASS first library clicks after Ctrl+N and Escape", flush=True)

    open_player(False)
    w.session.chord(0xFFE9, 0xFF51)  # Alt+Left, the shell's Back shortcut.
    check_library()
    print("PASS first library clicks after Back", flush=True)

    # Jump has a window-level shortcut. It can navigate while a page popup is
    # open, leaving the popup's anchor in the discarded player.
    open_player(True)
    quality()
    w.session.ctrl_k()
    w.node("Jump search", ("entry",))
    w.fill("Jump search", "The Sine Suite")
    w.click("Albums 1", ("radio button",))
    w.checked("Albums 1", True, ("radio button",))
    w.click(
        lambda label: label.startswith("The Sine Suite · Album · "),
        ("list item",),
        region=lambda rect: rect.x >= 320 and 156 < rect.y < 520,
    )
    w.node("Play album", BUTTON_ROLES)
    check_library()
    print("PASS Jump navigation clears a live Now Playing popup", flush=True)


def shell(w):
    # The blank titlebar must reach the Wayland compositor. Its controls must
    # keep the same pointer press inside Slint.
    w.point(245, 23)
    w.button("down")
    w.move(37, 26)
    w.button("up")
    log = w.session.profile / "native.log"
    until(
        lambda: re.search(r"xdg_toplevel#\d+\.move\(", log.read_text()),
        "Titlebar did not request a window move",
    )
    w.click_at(245, 23, code=273)
    w.click("Window menu…")
    until(
        lambda: ".show_window_menu(" in log.read_text(),
        "Titlebar did not request a window menu",
    )
    w.key(ESC)
    w.click_at(245, 23, count=2, hold=0.08)
    w.library_size_is(1744, 921)
    w.click_at(245, 23, count=2, hold=0.08)
    w.library_size_is(1280, 800)
    # Configure geometry arrives before the accessible controls reflow.
    w.click("maximize", region=lambda r: r.x < 1280)
    until(lambda: w.dimensions() == (1744, 921), "Maximise button did not maximise")
    w.click("maximize", region=lambda r: r.x > 1280)
    until(lambda: w.dimensions() == (1280, 800), "Maximise button did not restore")
    print(
        "PASS titlebar drag, window menu and double-click maximise/restore", flush=True
    )


def jump(w, config, check_playback=False):
    def sidebar(name):
        w.click(
            lambda label: label == name or label.startswith(name + " · "),
            ("list item",),
            region=lambda rect: rect.x < 232,
        )

    def theme(mode):
        sidebar("Settings")
        w.click("Appearance", ("page tab", "tab"))
        w.node("Theme mode")
        w.click(mode)
        w.checked(mode, True)
        sidebar("Home")
        w.node("Recently added")

    def search(query):
        w.point(240, 55)
        w.session.ctrl_k()
        w.node("Jump search", ("entry",))
        w.session.type(query)

    def scope(label):
        w.checked(label, True, ("radio button",))

    def chips_fit():
        genres = w.rect(
            w.node(lambda label: label.startswith("Genres "), ("radio button",))
        )
        close = w.rect(w.node("Close Jump", ("button",)))
        assert genres.x + genres.width <= close.x + close.width, (
            "Jump chips overflowed the popup"
        )

    def selected(prefix, *, different_from=None):
        def find():
            for label, role, node in w.session.nodes():
                if (
                    role == "list item"
                    and label.startswith(prefix)
                    and " · Album · " in label
                    and node.get_state_set().contains(Atspi.StateType.SELECTED)
                ):
                    title = label.split(" · ", 1)[0]
                    if title != different_from:
                        return title
            return None

        return until(find, f"No selected Jump album beginning with {prefix!r}")

    w.click("maximize")
    w.library_size_is(1744, 921)
    prefs = config / "theme.json"
    original_mode = (
        json.loads(prefs.read_text()).get("mode", "system-light-dark")
        if prefs.exists()
        else "system-light-dark"
    )
    theme("Light")
    search("The Sine Suite")
    scope("Top hit")
    assert selected("The Sine Suite") == "The Sine Suite"
    chips_fit()
    w.screenshot("jump-light-1744x921")
    w.key(ENTER)
    w.absent("Jump search", ("entry",))
    w.node("Play album", BUTTON_ROLES)
    w.click("Back")
    w.node("Recently added")
    w.click("Forward")
    w.node("Play album", BUTTON_ROLES)

    theme("Dark")
    search("Synthetic Album")
    w.node("Albums 50+", ("radio button",))
    w.session.chord(0xFFE1, 0xFF09)  # Shift+Tab wraps from Top hit to Genres.
    scope("Genres 0")
    w.node("No matching genres")
    w.key(ENTER)
    w.node("Jump search", ("entry",))
    w.click("Playlists 0", ("radio button",))
    scope("Playlists 0")
    w.node("No matching playlists")
    w.key(TAB)
    scope("Genres 0")
    w.key(TAB)
    scope("Top hit")
    w.key(TAB)
    scope("Albums 50+")
    w.key(TAB)
    scope("Artists 0")
    w.key(TAB)
    scope("Tracks 50+")
    for label in ("Artists 0", "Albums 50+"):
        w.session.chord(0xFFE1, 0xFF09)
        scope(label)
    first = selected("Synthetic Album")
    w.session.chord(0xFFE3, 0xFF57)  # Ctrl+End moves to the fiftieth album.
    last = selected("Synthetic Album", different_from=first)
    last_row = w.node(
        lambda label: label.startswith(last + " · Album · "), ("list item",)
    )
    assert 150 < w.rect(last_row).y < 550, (
        "The keyboard selection did not scroll into view"
    )
    w.session.chord(0xFFE3, 0xFF50)  # Ctrl+Home
    assert selected("Synthetic Album", different_from=last) == first
    w.key(DOWN)
    second = selected("Synthetic Album", different_from=first)
    w.session.type(" 0")
    assert selected("Synthetic Album") == second, "Refreshing lost the selected album"
    chips_fit()
    w.point(240, 55)
    w.screenshot("jump-dark-1744x921")
    w.key(ENTER)
    w.absent("Jump search", ("entry",))
    w.node("Play album", BUTTON_ROLES)
    w.node(second, ("label",))
    print(
        "PASS Jump Enter opens the selected top hit and Tab, Down, Enter opens the next album",
        flush=True,
    )
    print(
        "PASS Jump scope wrapping, chip click, empty scopes and selection after query refresh",
        flush=True,
    )

    w.click("Jump")
    w.click("Close Jump")
    w.absent("Jump search")
    w.click("Jump")
    w.click_at(100, 125)
    w.absent("Jump search")
    w.click("Jump")
    w.node("Jump search", ("entry",))
    w.key(ESC)
    w.absent("Jump search")
    w.key(ENTER)
    w.node("Jump search", ("entry",))
    w.key(ESC)
    w.absent("Jump search")
    print(
        "PASS Jump Escape restores focus, outside and Close dismiss, and back/forward work",
        flush=True,
    )
    theme(
        {
            "system-light-dark": "System",
            "light": "Light",
            "dark": "Dark",
            "black": "Black",
            "system-light-black": "System / black",
        }[original_mode]
    )
    w.click("maximize", region=lambda rect: rect.x > 1280)
    w.library_size_is(1280, 800)

    if check_playback:

        def track_action(number, modifier):
            search(TRACK + number)
            w.click("Tracks 1", ("radio button",))
            scope("Tracks 1")
            w.session.chord(modifier, 0xFF0D)
            w.absent("Jump search")

        w.click("Toggle queue")
        w.node(lambda label: label.startswith("2 tracks up next"))
        track_action("3", 0xFFE3)  # Ctrl+Enter
        w.node(lambda label: label.startswith("3 tracks up next"))
        track_action("2", 0xFFE9)  # Alt+Enter
        w.node(lambda label: label.startswith("4 tracks up next"))
        track_action("2", 0xFFE1)  # Shift+Enter
        w.playing(TRACK + "2")
        w.click("Close queue")
        print("PASS Jump Ctrl+Enter, Alt+Enter and Shift+Enter in Tracks", flush=True)


def seed_playlist(w):
    config = w.session.profile / "config/player"
    until(
        lambda: (
            "library sync complete"
            in (w.session.profile / "native.log").read_text(errors="replace")
        ),
        "Startup refresh did not finish",
        timeout=60,
    )
    with sqlite3.connect(config / "library.sqlite") as db:
        account, address = db.execute("SELECT id, address FROM servers").fetchone()
        assert address.rstrip("/") == SERVER
        ids = [
            row[0]
            for row in db.execute(
                "SELECT id FROM items WHERE kind='track' AND title LIKE ? ORDER BY title",
                (TRACK + "%",),
            )
        ]
        assert len(ids) == 3
        playlist = db.execute(
            """INSERT INTO items(server,kind,id,title,folded,duration,data,revision)
               VALUES(?, 'playlist', 'interaction-proof', 'Interaction fixture',
                      'interaction fixture', 18, ?, zeroblob(32))
               ON CONFLICT(server,kind,id) DO UPDATE SET revision=excluded.revision
               RETURNING rowid""",
            (
                account,
                json.dumps(
                    dict(
                        id="interaction-proof", name="Interaction fixture", songCount=3
                    )
                ),
            ),
        ).fetchone()[0]
        db.executemany(
            "INSERT OR REPLACE INTO playlist_entries VALUES(?,?,?)",
            [(playlist, i, track) for i, track in enumerate(ids)],
        )


def browse(w):
    seed_playlist(w)

    def sidebar(name):
        w.click(
            lambda n: n == name or n.startswith(name + " · "),
            ("list item",),
            region=lambda r: r.x < 232,
        )

    def filter_page(name):
        sidebar(name)
        w.node("Filter " + name.lower(), ("entry",))

    def detail(name, aria, search):
        w.fill("Filter " + name.lower(), search)
        w.node("1 " + name.lower().removesuffix("s"))
        w.click(
            lambda n: n == search or n.startswith(search + " · "),
            ("button", "list item"),
            region=lambda r: r.x >= 232,
            fy=0.3,
        )
        w.node(aria)

    sidebar("Home")
    w.node("Recently added")
    forward = w.lookup("Scroll Recently added forward", BUTTON_ROLES)
    if forward and forward.get_state_set().contains(Atspi.StateType.ENABLED):
        w.click("Scroll Recently added forward")
        w.click("Scroll Recently added back")
    filter_page("Albums")
    w.click("List", ("radio button",))
    w.checked("List", True, ("radio button",))
    w.click("Grid", ("radio button",))
    w.checked("Grid", True, ("radio button",))
    w.click("Grid size", ("slider",), fx=0.75)
    w.click(
        lambda n: n.startswith("Sorted ascending") or n.startswith("Sorted descending")
    )
    prefs = w.session.profile / "config/player/views.json"

    def lossless():
        return (
            json.loads(prefs.read_text())
            .get("browse:albums", {})
            .get("lossless", False)
        )

    before = lossless()
    w.click("Lossless")
    until(lambda: lossless() != before, "Lossless filter preference did not change")
    if lossless():
        w.click("Lossless")
        until(lambda: not lossless(), "Lossless filter stayed on")
    w.fill("Filter albums", "patina missing fixture")
    w.node("No albums match")
    w.click("Clear text filter")
    w.absent("No albums match")
    detail("Albums", "Play album", "The Sine Suite")
    w.click("Patina Test Ensemble")
    w.node("Artist information")
    w.click("Artist information")
    w.node("About this artist")
    w.key(ESC)
    w.absent("About this artist")
    w.click("Back")
    # Previous walks may have removed or reordered queue entries.
    w.click("Play album")
    w.playing(TRACK + "1")
    w.loop_mode("Track")
    w.click("Toggle queue")
    w.node(lambda n: n.startswith("2 tracks up next"))
    w.click("Play next", region=lambda r: r.y < 260)
    w.node(lambda n: n.startswith("5 tracks up next"))
    w.click("Add to queue", region=lambda r: r.y < 260)
    w.node(lambda n: n.startswith("8 tracks up next"))
    w.click("Close queue")
    print(
        "PASS Home, album grid/list, filter, album actions and artist popover",
        flush=True,
    )

    filter_page("Artists")
    detail("Artists", "Play all", "Patina Test Ensemble")
    filter_page("Album artists")
    detail("Album artists", "Play all", "Patina Test Ensemble")
    filter_page("Genres")
    detail("Genres", "Filter albums", "Ambient")
    w.click(lambda n: n.endswith(" · Remove"))
    w.absent(lambda n: n.endswith(" · Remove"))
    filter_page("Playlists")
    detail("Playlists", "Play playlist", "Interaction fixture")
    print("PASS artist, album artist, genre and playlist routes", flush=True)

    filter_page("Tracks")
    w.fill("Filter tracks", "Continuous Sine Part")
    # The full development mirror has 100,000 tracks.
    w.node("3 tracks", timeout=45)

    def row(n):
        return n.startswith(TRACK + "2 ·")

    w.click(row, ("list item",), fx=0.2)
    until(
        lambda: (
            w.node(row, ("list item",))
            .get_state_set()
            .contains(Atspi.StateType.SELECTED)
        ),
        "Track was not selected",
    )
    w.click(row, ("list item",), code=273, fx=0.2)
    w.node("Go to album", ("button",))
    w.click("Go to album", ("button",))
    w.node("Play album")
    w.click("Back")
    w.node("Filter tracks", ("entry",))
    w.fill("Filter tracks", "Continuous Sine Part 2")
    w.node("1 track", timeout=45)
    w.click(row, ("list item",), count=2, fx=0.2)
    w.playing(TRACK + "2")
    w.click(row, ("list item",), code=273, fx=0.2)
    w.click("Go to album", ("button",))
    w.click("Play album")
    w.playing(TRACK + "1")
    print(
        "PASS tracks filter, click selection, row menu and double-click playback",
        flush=True,
    )


def queue_and_transport(w):
    w.click("Open Now Playing")
    w.click(lambda n: n.startswith("Next up · " + TRACK + "2"))
    w.playing(TRACK + "2")
    w.click("Previous")
    w.playing(TRACK + "1")
    w.click("Toggle queue")
    w.node("Close queue")

    def queue(r):
        return r.x >= 960

    def upcoming(track):
        return w.node(
            lambda n: n.startswith(TRACK + track), ("list item",), region=queue
        )

    second, third = (w.coordinates(upcoming(track)) for track in ("2", "3"))
    w.drag_at(second, (third[0], third[1] + 13))
    until(
        lambda: w.rect(upcoming("3")).y < w.rect(upcoming("2")).y,
        "Queue drag did not change the next-up order",
    )
    w.click(lambda n: n.startswith(TRACK + "2"), ("list item",), region=queue, code=273)
    w.node("Remove from queue")
    w.key(ESC)
    w.absent("Remove from queue")
    w.click(lambda n: n.startswith(TRACK + "2"), ("list item",), region=queue, code=273)
    w.click("Play next")
    until(
        lambda: w.rect(upcoming("2")).y < w.rect(upcoming("3")).y,
        "Queue menu's Play next did not change the next-up order",
    )
    w.click("Close queue")
    w.absent("Close queue")
    w.click("Back to library")
    w.node("Open Now Playing")

    def transport(r):
        return r.y >= 720

    w.click("Playback position", ("slider",), region=transport, fx=0.55)
    w.position_is(6 * 0.55)
    w.click("Mute", region=transport)
    w.click("Unmute", region=transport)
    w.click(lambda n: n.startswith("Stream quality:"), region=transport)
    w.node("Stream quality")
    w.key(ESC)
    w.absent("Stream quality")
    w.click("Lyrics", region=transport)
    w.node("No lyrics yet for this one")
    w.key(ESC)
    w.node("Open Now Playing")
    w.click("Toggle queue")
    w.node("Queue tracks")
    w.click(
        lambda n: n.startswith("Tracks · "), ("list item",), region=lambda r: r.x < 232
    )
    w.fill("Filter tracks", "Continuous Sine Part 3")
    w.node("1 track", timeout=45)
    row = w.node(
        lambda n: n.startswith(TRACK + "3"),
        ("list item",),
        region=lambda r: 232 < r.x < 960,
    )
    x, y = w.coordinates(upcoming("3"))
    w.drag_at(w.coordinates(row, fx=0.2), (x, y + 30))
    w.node(lambda n: n.startswith("3 tracks up next"))
    w.click(lambda n: n.startswith(TRACK + "3"), ("list item",), region=queue, code=273)
    w.click("Remove from queue")
    w.node(lambda n: n.startswith("2 tracks up next"))
    w.click("Clear queue")
    w.node("The queue is empty")
    w.click("Close queue")
    print(
        "PASS queue menu/clear, compact transport, seek and playback",
        flush=True,
    )


def settings(w):
    w.click(
        lambda n: n.startswith("127.0.0.1") and " · " in n,
        ("button",),
        region=lambda r: r.x < 232,
    )
    w.click("Close server switcher")
    w.absent("Close server switcher")
    w.click(
        lambda n: n.startswith("127.0.0.1") and " · " in n,
        ("button",),
        region=lambda r: r.x < 232,
    )
    w.click("Server settings")
    w.click("Remove server…")
    w.node("Remove server", ("button",))
    w.click("Cancel", ("button",))
    w.absent("Remove server", ("button",))
    w.click("Remove server…")
    w.key(ESC)
    w.absent("Remove server", ("button",))
    w.click("Edit connection")
    w.node("Server address", ("entry",))
    w.click("Cancel", ("button",))
    w.absent("Server address", ("entry",))

    def tab(title, expected):
        w.click(title, ("page tab", "tab"))
        w.node(expected)

    tab("General", "Pick up where you stopped")
    w.screenshot("settings-no-style-import")
    restore = "Pick up where you stopped"
    prefs = w.session.profile / "config/player/prefs.json"

    def restore_enabled():
        return (
            json.loads(prefs.read_text()).get("restoreQueue", True)
            if prefs.exists()
            else True
        )

    original = restore_enabled()
    w.click(restore)
    until(
        lambda: restore_enabled() != original, "Queue restore preference did not change"
    )
    w.click(restore)
    until(
        lambda: restore_enabled() == original, "Queue restore preference stayed changed"
    )
    w.click("Clear cache…")
    w.click("Keep")
    w.absent("Keep", BUTTON_ROLES)
    tab("Playback", "Spread artists")
    w.node("Keep adding songs so Shuffle all never runs out; after everything has played, it starts a fresh pass.")
    w.point(650, 600)
    for _ in range(15):
        gain = w.lookup("ReplayGain mode")
        preamp = w.lookup("Preamp", ("slider",))
        if gain and preamp and 170 < w.rect(gain).y < 650 and w.rect(preamp).y < 800:
            break
        w.input("wheel 2")
        time.sleep(0.15)
    else:
        raise AssertionError("Could not scroll to ReplayGain settings")
    w.click("Per track", ("radio button",))
    w.checked("Per track", True, ("radio button",))
    w.click("Automatic", ("radio button",))
    w.checked("Automatic", True, ("radio button",))
    preamp = w.node("Preamp", ("slider",))
    w.drag_at(w.coordinates(preamp, 0.23, 0.15), w.coordinates(preamp, 0.8, 0.89))
    until(
        lambda: abs(json.loads(prefs.read_text())["gainPreampDb"] - 9) < 0.4,
        "Settings scrolling interrupted the ReplayGain preamp drag",
    )
    w.click("Restore defaults", region=lambda r: r.y > 100)
    until(
        lambda: json.loads(prefs.read_text())["gainPreampDb"] == 0,
        "ReplayGain defaults were not restored",
    )
    tab("Appearance", "Theme mode")
    w.click("Light")
    w.checked("Light", True)
    w.click("Dark")
    w.checked("Dark", True)
    tab("Now Playing", "Now Playing progress style")

    def bar_row(r):
        return r.y > 350

    w.click("Bar", ("radio button",), region=bar_row)
    w.checked("Bar", True, ("radio button",), region=bar_row)
    w.click("Waveform", ("radio button",), region=bar_row)
    w.checked("Waveform", True, ("radio button",), region=bar_row)
    layout_preferences = w.session.profile / "config/player/views.json"
    for label, value in zip(
        LYRIC_LAYOUTS, ("lyrics-left", "over-colour", "under-cover")
    ):
        w.click(label, ("radio button",))
        w.checked(label, True, ("radio button",))
        until(
            lambda: (
                json.loads(layout_preferences.read_text())
                .get("ui", {})
                .get("lyrics", {})
                .get("layout")
                == value
            ),
            f"{label} was not saved",
        )
    w.click("Lyrics left", ("radio button",))
    w.checked("Lyrics left", True, ("radio button",))
    w.point(680, 620)
    w.input("wheel 5")
    for enabled in (False, True):
        w.click("Moving background")
        until(lambda: json.loads(layout_preferences.read_text())["ui"]["nowPlaying"]["movingBackground"] == enabled,
              "Moving background preference did not persist")
    tab("Shortcuts", "Jump to music or an action")
    w.absent("Styles")
    tab("About", "Copy diagnostics")
    w.click("Copy diagnostics")
    w.node("Diagnostics copied.")
    w.click("Dismiss")
    w.absent("Diagnostics copied.")
    print(
        "PASS server switcher, server editor and confirmation, settings tabs, toggles and toast",
        flush=True,
    )



def library_settings(w):
    # The headless app gets its own HOME. Use the audio crate's read-only MP3 fixture.
    music = Path(w.session.env["HOME"]) / "Music"
    music.mkdir(exist_ok=True)
    fixture = ROOT / "crates/pp-audio/tests/fixtures/short-silence.mp3"
    for index in range(10_000):
        shutil.copyfile(fixture, music / f"Track {index + 1:05}.mp3")

    w.click("Library", ("page tab", "tab"))
    w.node("Patina plays these folders alongside your server. New files appear by themselves.")
    add = w.node("Add folder…", ("button",))
    path = w.node("Enter folder path", ("button",))
    assert w.rect(path).y >= w.rect(add).y + w.rect(add).height
    w.click("Enter folder path")
    w.fill("Music folder path", "~/Music")
    w.click("Add folder", ("button",))
    w.node(lambda name: name.startswith("Cancel scan of "), ("button",))
    w.node("~/Music")
    w.node(
        lambda name: name.startswith("Scanned ") and name.endswith(" · 10,000 tracks"),
        timeout=60,
    )
    w.point(1010, 215)
    w.screenshot("library-settings-polished")
    print("PASS Library card, home-relative path entry and display, relative scan status, 10,000 tracks", flush=True)

def narrow(w, config, baseline):
    prepare_queue(w, config, size=(900, 600), replay=True)
    w.loop_mode("Track")
    w.playback(True)
    w.click("Open Now Playing")
    w.node("Back to library")
    w.point(440, 420)
    w.input("wheel 3")
    time.sleep(0.25)
    node = w.node("Playback position", ("slider",))
    w.drag_at(w.coordinates(node, 0.26, 0.24), w.coordinates(node, 0.76, 0.84))
    try:
        w.position_is(6 * 0.76)
    except AssertionError as error:
        if not baseline:
            raise
        print(f"FAIL diagonal seek at minimum size: {error}", flush=True)
    else:
        print("PASS diagonal seek at minimum size", flush=True)
        w.screenshot("narrow-seek")
    w.click("Toggle queue")
    w.node("Close queue")
    if not baseline:
        time.sleep(0.3)
        w.click_at(800, 490)
        w.node("Close queue", timeout=2)
    w.click_at(180, 250)
    w.absent("Close queue")
    w.click("Back to library")
    w.node("Open Now Playing")
    w.click("Toggle queue")
    w.node("Close queue")
    w.click_at(300, 210)
    w.absent("Close queue")
    print("PASS narrow queue outside dismissal and collapse", flush=True)

    if not baseline:
        w.click(lambda label: label.startswith("Albums · "), ("list item",))
        w.click("Grid", ("radio button",))

        def behind_overlay(rect):
            return (
                232 <= rect.x < 470
                and 140 < rect.y < 390
                and rect.width >= 100
                and rect.height >= 100
            )

        # Browse can change the saved album sort and grid size earlier in the walk.
        first_album = w.node(
            bool, ("button", "list item"), region=behind_overlay
        ).get_name()
        w.click("Open Now Playing")
        w.click("Toggle queue")
        w.node("Close queue")
        w.click("Back to library")
        w.node("Open Now Playing")
        w.click(first_album, ("button", "list item"), region=behind_overlay, fy=0.3)
        w.node("Play album")
        w.absent("Close queue")
        w.screenshot("now-playing-exit-first-click")
        print("PASS first album click after collapse with an overlay queue", flush=True)


def mockup_fixture(profile, variant="warm"):
    """Use the approved demo's own cues and artwork in the Slint proof window."""
    page = (ROOT / "design/mockups/now-playing-v2.html").read_text()
    cues = ast.literal_eval(
        re.search(r"const cues = (\[.*?\]);", page, re.S)[1].replace("null", "None")
    )
    covers = json.loads(re.search(r"const cards = (\{.*?\});", page)[1])
    cover = profile / f"{variant}.webp"
    cover.write_bytes(base64.b64decode(covers[variant].split(",", 1)[1]))
    lines = profile / "mockup-cues.json"
    lines.write_text(json.dumps(cues))
    return {"PP_FIXTURE_COVER": str(cover), "PP_FIXTURE_CUES": str(lines)}


def synced_lyrics(w):
    fixture = ROOT / "target/debug/examples/np_fixture"
    w.session.env.update(mockup_fixture(w.session.profile))
    w.session.env["PP_FIXTURE_NEXT_COVER"] = mockup_fixture(w.session.profile, "cool")["PP_FIXTURE_COVER"]
    w.start(fixture, "lyrics-fixture")
    log = w.session.profile / "lyrics-fixture.log"

    def sought(seconds, label, tolerance=0.1):
        def latest():
            positions = re.findall(r"FIXTURE_SEEK (\d+\.\d+)", log.read_text())
            return positions and abs(float(positions[-1]) - seconds) < tolerance

        until(latest, f"{label} did not seek to {seconds:.2f}s")

    def open_player():
        w.click("Open Now Playing")
        w.node("Synced lyrics")
        w.node("Lyrics lines")

    for i, label in enumerate(LYRIC_LAYOUTS):
        if i:
            w.click("Settings", ("list item",))
            w.click("Now Playing", ("page tab", "tab"))
            w.click(label, ("radio button",))
            w.checked(label, True, ("radio button",))
            open_player()
        else:
            w.node("Synced lyrics")
            w.node("Lyrics lines")
            w.click("Playback position", ("slider",), fx=79.5 / 242)
            w.click("Play")
            w.node("Line 15 of 40")
            w.click("Pause")
            w.click("Playback position", ("slider",), fx=0.2)
            w.key(102)  # Home
            sought(0, "Keyboard Home")
            w.node("Line 1 of 40")
            w.key(106)  # Right
            sought(5, "Keyboard Right")
            w.node("Line 2 of 40")
            w.click("Play")
        viewport = w.rect(w.node("Lyrics lines"))
        seekbar = w.rect(w.node("Playback position", ("slider",)))
        if i == 0:
            assert viewport.x + viewport.width <= seekbar.x
        else:
            assert viewport.y + viewport.height <= seekbar.y
        waveform = w.node("Playback position", ("slider",))
        w.drag_at(w.coordinates(waveform, 0.13), w.coordinates(waveform, 0.72))
        sought(242 * 0.72, f"{label} waveform drag", 2)
        w.click("Playback position", ("slider",), fx=0.42)
        sought(242 * 0.42, f"{label} waveform", 1)
        w.node("Line 18 of 40")
        w.click(
            "With the sun on our shoulders",
            ("button",),
            region=lambda r: viewport.y <= r.y < viewport.y + viewport.height,
        )
        sought(105, f"{label} lyric")
        w.node("Line 19 of 40")
        viewport = w.rect(w.node("Lyrics lines"))
        w.point(viewport.x + viewport.width / 2, viewport.y + viewport.height / 2)
        w.input("wheel 3")
        w.click("Back to current line")
        # The list owns one keyboard stop. Shift+Tab reaches the floating cog.
        w.session.chord(0xFFE1, 0xFF09)
        w.key(28)
        w.node("Close lyrics options")
        w.key(ESC)
        w.absent("Close lyrics options")
        w.click("Lyrics options")
        w.node("Close lyrics options")
        time.sleep(0.35)
        alternate = LYRIC_LAYOUTS[(i + 1) % len(LYRIC_LAYOUTS)]
        w.click(alternate, ("radio button",))
        w.checked(alternate, True, ("radio button",))
        until(lambda: w.rect(w.node("Lyrics lines")).x != viewport.x
              or w.rect(w.node("Lyrics lines")).width != viewport.width,
              "Quick menu did not move the lyrics column")
        w.click(label, ("radio button",))
        w.checked(label, True, ("radio button",))
        w.click("Advance lyrics by half a second")
        w.node("0.5 s")
        w.click("Delay lyrics by half a second")
        w.node("0 s")
        w.click("Close lyrics options")
        w.absent("Close lyrics options")
        w.click("Lyrics options")
        w.node("Close lyrics options")
        w.click_at(30, 90)
        w.absent("Close lyrics options")
        w.click("Lyrics options")
        w.node("Close lyrics options")
        time.sleep(0.35)
        hide = until(lambda: next((n for label, role, n in w.session.nodes()
                                   if label == "Hide lyrics" and role == "button"
                                   and n.get_parent().get_role_name() == "frame"
                                   and not n.get_parent().get_name()), None),
                     "Missing Hide lyrics in the open menu")
        w.click_at(*w.coordinates(hide))
        w.absent("Lyrics lines")
        # Also exercise the compact transport button in the Under cover layout.
        w.click("Show lyrics", ("button",), region=lambda r: (r.width > 100) == (i < 2))
        w.node("Lyrics lines")
        w.key(ESC)
        w.node("Open Now Playing")
        open_player()
        # The fixture can briefly publish a stale header node after reopening.
        # The fixed left header control is visible at this window coordinate.
        w.click_at(26, 23)
        w.node("Open Now Playing")
        print(
            f"PASS {label}, waveform and lyric seeks, full list, offset, Escape and collapse",
            flush=True,
        )

    open_player()
    for title, state in (("After the Rain", "No lyrics yet for this one"), ("Field Notes", "Synced lyrics")):
        seek = w.rect(w.node("Playback position", ("slider",)))
        w.click(lambda n: n.startswith("Next up · " + title))
        for status in ("Loading lyrics…", state):
            w.node(status)
            w.node("Lyrics lines")
            assert abs(w.rect(w.node("Playback position", ("slider",))).x - seek.x) < 2
    print("PASS Next up keeps the reading layout through loading, empty and synced states", flush=True)

    # Exercise the long-title and CJK data independently of the mockup fixture.
    w.app.terminate()
    w.app.wait(15)
    for key in ("PP_FIXTURE_CUES", "PP_FIXTURE_COVER", "PP_FIXTURE_NEXT_COVER"):
        w.session.env.pop(key, None)
    w.session.env.update(
        PP_FIXTURE_LAYOUT="c", PP_FIXTURE_SIZE="900x600", PP_FIXTURE_REDUCED_MOTION="1"
    )
    w.start(fixture, "lyrics-stress")
    # Mutter can reapply the preferred width after the initial configure. Resize
    # the real client edge before checking a long cue in the minimum-size window.
    width, height = w.dimensions()
    if (width, height) != (900, 600):
        w.point(width - 2, height - 2)
        w.button("down")
        try:
            w.input(f"move {900 - width} {600 - height}")
            time.sleep(.25)
        finally:
            w.button("up")
        until(lambda: w.dimensions() == (900, 600), "Fixture did not resize to 900×600")
    w.node("Synced lyrics")
    cue = w.node("Line 51 of 400")
    w.point(875, 420)
    w.input("wheel 6")
    # The outer player view scrolls the deck as well as the lyric viewport.
    # Give its geometry time to settle before reading the Play hit region.
    time.sleep(0.35)
    w.click("Play", region=lambda r: 0 < r.x < 900 - r.width and 0 < r.y < 600 - r.height)
    w.node("Pause", BUTTON_ROLES)
    # Read the stable footer directly. Walking all 400 AT-SPI rows can take
    # longer than one cue under load, missing a line that was actually painted.
    def cue_advanced():
        match = re.fullmatch(r"Line (\d+) of 400", cue.get_name())
        return match and int(match[1]) > 51

    until(cue_advanced, "Reduced-motion cue did not advance", timeout=40)
    w.click("Pause")
    w.node("Lyrics lines")
    w.key(ESC)
    w.node("Open Now Playing")
    print(
        "PASS narrow long CJK lyrics and reduced-motion cue advance and exit",
        flush=True,
    )
    w.app.terminate()
    w.app.wait(15)


def minimize(w):
    w.click("minimize")
    log = w.session.profile / "native.log"
    until(
        lambda: ".set_minimized()" in log.read_text(),
        "Minimise did not request a compositor action",
    )
    w.app.terminate()
    w.app.wait(15)
    print("PASS title bar minimise", flush=True)


def main():
    def a11y_warning(domain, level, message):
        # The Fedora registry logs these for Slint's tree-change events. State
        # queries work normally and other accessibility warnings stay visible.
        if not message.removeprefix("AT-SPI: ").startswith(
            (
                "AddAccessible with unknown signature",
                "Unknown signature so for RemoveAccessible",
            )
        ):
            GLib.log_default_handler(domain, level, message, None)

    GLib.log_set_handler("atspi", GLib.LogLevelFlags.LEVEL_WARNING, a11y_warning)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--baseline",
        action="store_true",
        help="report independent Now Playing failures",
    )
    parser.add_argument(
        "--replay",
        metavar="PROFILE",
        help="reuse a private interaction proof profile under target/native-proof",
    )
    parser.add_argument(
        "--binary", type=Path, default=ROOT / "target/debug/patina-player-native"
    )
    parser.add_argument(
        "--phase",
        choices=("all", "narrow", "library", "jump", "settings", "lyrics", "now-playing-exit",
                 "next-pointer", "credit-exits", "input", "input-fuzz", "input-replacement",
                 "input-badge", "input-focus", "input-cover", "playback-clicks", "refocus", "titlebar", "topbar", "for-you", "server-activity", "play-on", "casting-settings"),
        default="all",
    )
    parser.add_argument("--fuzz-surface", help="repeat one named screen in the input-fuzz phase")
    parser.add_argument("--paused", action="store_true", help="run the input-fuzz phase paused")
    args = parser.parse_args()
    if args.paused and args.phase != "input-fuzz":
        parser.error("--paused is only for input-fuzz; playback-clicks runs both states")
    profile_name = (
        args.replay or "interaction-" + Path(os.environ["XDG_RUNTIME_DIR"]).name
    )
    assert profile_name.startswith("interaction-pp-headless-")
    session = Session(profile_name)
    assert session.profile.resolve().parent == WORK.resolve()
    print(f"Private proof output {session.profile.relative_to(ROOT)}", flush=True)
    config = session.profile / "config/player"
    if args.replay:
        with sqlite3.connect(config / "library.sqlite") as db:
            assert {
                row[0].rstrip("/") for row in db.execute("SELECT address FROM servers")
            } == {SERVER}
    else:
        config.mkdir()
    receiver = None
    pairing_fixture = None
    try:
        session.prepare()
        if args.phase in ("play-on", "casting-settings"):
            views_path = config / "views.json"
            if views_path.exists():
                views = json.loads(views_path.read_text())
                for key in ("cast.outputs", "cast.tvScreen"):
                    views.pop(key, None)
                views_path.write_text(json.dumps(views))
            from play_on import Receiver
            receiver = Receiver(session.env, settings=args.phase == "casting-settings")
        if args.phase == "casting-settings":
            from play_on import PairingFixture
            pairing_fixture = PairingFixture(session)
        walk = Walk(session, args.binary)
        if args.phase in ("all", "input", "input-fuzz", "input-replacement", "input-badge", "input-focus", "playback-clicks", "refocus", "titlebar"):
            session.env["PATINA_DEBUG_INPUT"] = "0" if args.phase == "input" else "1"
        if args.phase == "input" or args.baseline:
            session.env["PATINA_LOG"] += ",input=info"
        if args.phase == "lyrics":
            synced_lyrics(walk)
            return
        walk.start()
        if not args.replay:
            onboard(walk)
        replay = bool(args.replay)
        if args.phase in ("all", "topbar") and not args.baseline:
            from topbar import exercise
            prepare_queue(walk, config, size=(1744, 921), replay=replay, long_first=True, topbar_art=True)
            exercise(walk)
            replay = True
        if args.phase in ("all", "server-activity") and not args.baseline:
            from server_activity import exercise as server_activity
            prepare_queue(walk, config, size=(1744, 921), replay=replay, long_first=True)
            server_activity(walk)
            replay = True
        if args.phase in ("all", "for-you") and not args.baseline:
            from for_you import exercise
            # Give the app and gsettings the same private reduced-motion preference.
            session.env["GSETTINGS_BACKEND"] = "keyfile"
            prepare_queue(walk, config, size=(1744, 921), replay=replay, long_first=True)
            exercise(walk, config)
            replay = True
        if args.phase == "all" and not args.baseline:
            playback_regression(walk, config, replay)
            replay = True
        if args.phase in ("input", "input-replacement", "input-badge", "input-focus", "input-cover", "refocus", "titlebar"):
            prepare_queue(walk, config, replay=replay, long_first=True)
            walk.loop_mode("Track")
            walk.playback(True)
        if args.phase == "input":
            from input_fuzz import round_trip
            round_trip(walk)
        elif args.phase == "input-replacement":
            from input_fuzz import replaced_jump_target
            replaced_jump_target(walk)
        elif args.phase == "input-badge":
            from input_fuzz import hidden_play_badge
            hidden_play_badge(walk)
        elif args.phase == "input-focus":
            from input_fuzz import focus_after_navigation
            focus_after_navigation(walk)
        elif args.phase == "input-cover":
            from input_fuzz import missing_cover
            missing_cover(walk, config)
        elif args.phase == "refocus":
            from refocus import refocus
            refocus(walk)
        elif args.phase == "titlebar":
            from refocus import titlebar
            titlebar(walk)
        elif args.phase == "playback-clicks":
            playback_regression(walk, config, replay)
        elif args.phase == "input-fuzz":
            from input_fuzz import fuzz
            prepare_queue(walk, config, replay=replay, long_first=True)
            walk.loop_mode("Track")
            walk.playback(not args.paused)
            seed_playlist(walk)
            fuzz(walk, args.fuzz_surface, playing=not args.paused)
        elif args.phase == "play-on":
            from play_on import exercise
            prepare_queue(walk, config, replay=replay, long_first=True)
            walk.loop_mode("Track")
            exercise(walk, receiver)
        elif args.phase == "casting-settings":
            from play_on import exercise_settings
            prepare_queue(walk, config, replay=replay, long_first=True)
            exercise_settings(walk, receiver, pairing_fixture)
        elif args.phase == "settings":
            prepare_queue(walk, config, replay=replay, long_first=True)
            walk.loop_mode("Track")
            walk.playback(True)
            settings(walk)
            library_settings(walk)
        elif args.phase == "jump":
            prepare_queue(walk, config, replay=replay)
            walk.loop_mode("Track")
            walk.playback(True)
            jump(walk, config, check_playback=True)
        elif args.phase not in ("narrow", "for-you", "server-activity", "topbar"):
            if args.phase == "all" and not args.baseline:
                from refocus import refocus, titlebar
                walk.playback(True)
                titlebar(walk)
                refocus(walk)
            prepare_queue(walk, config, check_migration=not args.baseline, replay=replay)
            walk.loop_mode("Track")
            walk.playback(True)
            if args.phase in ("all", "credit-exits") and not args.baseline:
                credit_exits(walk)
                if args.phase == "all":
                    # Artist Play all follows its table order. Reinstate the known album order.
                    prepare_queue(walk, config, replay=True)
                    walk.loop_mode("Track")
                    walk.playback(True)
            if args.phase in ("all", "next-pointer") and not args.baseline:
                next_pointer(walk)
            if args.phase == "all":
                failures = now_playing(walk, args.baseline)
                now_playing_edges(walk, args.baseline)
                assert not failures, failures
            if args.phase in ("all", "now-playing-exit") and not args.baseline:
                now_playing_exit(walk)
            if args.phase not in ("now-playing-exit", "next-pointer", "credit-exits") and not args.baseline:
                shell(walk)
                walk.play_track(LONG_TRACK)
                jump(walk, config)
                browse(walk)
                queue_and_transport(walk)
                walk.play_track(LONG_TRACK)
                settings(walk)
        if args.phase in ("all", "narrow", "now-playing-exit") and (
            not args.baseline or args.phase == "narrow"
        ):
            narrow(walk, config, args.baseline)
        if args.phase == "all" and not args.baseline:
            minimize(walk)
            synced_lyrics(walk)
        else:
            # The fuzz can enable background playback. Pause before exercising
            # close so the proof still shuts down after that preference change.
            if walk.mpris("PlaybackStatus") == "Playing":
                walk.player_method("Pause")
                until(lambda: walk.mpris("PlaybackStatus") != "Playing", "Player did not pause for shutdown")
            walk.click("close")
            walk.app.wait(15)
    except Exception:
        if "walk" in locals() and walk.app and walk.app.poll() is None:
            try:
                walk.screenshot("failure")
            except Exception as error:
                print(f"Failure screenshot unavailable ({error})", flush=True)
        raise
    finally:
        session.close()
        if receiver:
            receiver.close()
        if pairing_fixture:
            pairing_fixture.close()


if __name__ == "__main__":
    main()

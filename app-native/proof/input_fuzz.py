"""Seeded pointer coverage using AT-SPI geometry and native trace readback."""

import random
import re
import sqlite3
import time
from zipfile import ZipFile

from PIL import Image, ImageStat
from io import BytesIO

from session import Atspi, GLib

ROLES = {
    "button", "toggle button", "list item", "radio button", "page tab",
    "tab", "check box", "switch", "slider", "entry",
}
WINDOW_ACTIONS = {"close", "minimize", "maximize"}
SEED = 20261126
TRACE_RE = re.compile(r"\binput: (.*) event=\"([^\"]+)\"")


def sidebar(w, title):
    w.click(
        lambda n: n == title or n.startswith(title + " · "),
        ("list item",), region=lambda r: r.x < 232,
    )


def developer(w):
    for code in (29, 42, 32):
        w.session.remote_call("NotifyKeyboardKeycode", "(ub)", (code, True))
    for code in (32, 42, 29):
        w.session.remote_call("NotifyKeyboardKeycode", "(ub)", (code, False))


def trace_path(w):
    return w.session.profile / "state/patina-player/logs/patina.log"


def recent(w, offset):
    with trace_path(w).open() as log:
        log.seek(offset)
        return log.read()


def round_trip(w):
    """Exercise both manual toggles and inspect the actual single-file report."""
    from interactions import ESC, until

    offset = trace_path(w).stat().st_size
    sidebar(w, "Settings")
    w.click("About", ("page tab", "tab"))
    report_target = w.coordinates(w.node("Record a bug"))
    # Prove there was no unsolicited trace output before opting in.
    assert not TRACE_RE.search(recent(w, offset))
    w.click("Input tracing")
    until(lambda: "trace-start" in trace_path(w).read_text(), "About toggle did not start tracing")
    w.click("About", ("page tab", "tab"), count=2)
    developer(w)
    w.click("Input")
    w.node("Show hit areas")
    w.click("Show hit areas")
    w.click_at(*report_target)
    w.input("wheel 1")
    directory = w.session.profile / "state/patina-player/bug-reports"
    time.sleep(0.3)
    assert not any(directory.glob("*.zip")), "Developer overlay clicked through to About"
    w.point(120, 265)
    w.screenshot("input-overlay")
    w.click("Hide developer overlay")
    w.click("Record a bug")
    w.node(lambda name: name.startswith("Saved to "))
    path = next(directory.glob("*.zip"))
    assert path.stat().st_mode & 0o777 == 0o600
    with ZipFile(path) as bundle:
        assert set(bundle.namelist()) == {"input.log", "window.png"}
        trace = bundle.read("input.log").decode()
        for event in ("press", "click", "double-click", "release", "scroll", "key",
                      "focus", "overlay-open", "navigate"):
            assert event in trace, event
        assert "Record a bug" in trace and "accepted=true" in trace
        shot = Image.open(BytesIO(bundle.read("window.png")))
        assert shot.width >= 900 and shot.height >= 600
        assert max(ImageStat.Stat(shot.convert("RGB")).stddev) > 10, "Empty screenshot"
        shot.save(w.session.profile / "bug-report-window.png")
    w.click("Input tracing")
    until(lambda: "trace-stop" in trace_path(w).read_text(), "About toggle did not stop tracing")
    offset = trace_path(w).stat().st_size
    w.point(140, 200)
    sidebar(w, "Home")
    time.sleep(0.25)
    assert not TRACE_RE.search(recent(w, offset)), "Trace output while disabled"
    developer(w)
    w.click("Input tracing", region=lambda r: r.x > 680)
    w.click("Hide developer overlay")
    w.key(ESC)
    print(f"PASS input toggle, developer panel, hit areas and ZIP recording ({path.stat().st_size} bytes)", flush=True)


def replaced_jump_target(w):
    """Change the data behind a held virtual result with the search field."""
    from interactions import ESC

    sidebar(w, "Home")
    w.session.ctrl_k()
    w.fill("Jump search", "The Sine Suite")
    original = w.node(lambda n: n.startswith("The Sine Suite · Album · "), ("list item",))
    point = w.coordinates(original)
    w.point(*point)
    offset = trace_path(w).stat().st_size
    w.button("down")
    try:
        # The search field still owns keyboard focus until a result is clicked.
        w.session.chord(0xFFE3, ord("a"))
        w.session.type("Shared Voices")
        w.node(lambda n: n.startswith("Shared Voices · Album · "), ("list item",))
    finally:
        w.button("up")
    time.sleep(0.3)
    assert w.lookup("Jump search", ("entry",)), recent(w, offset)
    w.key(ESC)
    sidebar(w, "Albums")
    w.node("Filter albums", ("entry",))
    print("PASS held Jump result cannot activate a replacement; first sidebar click lands", flush=True)


def focus_after_navigation(w):
    """Reopen Jump directly after an accessible Album to Artist navigation."""
    from interactions import ENTER, until

    sidebar(w, "Home")
    w.session.ctrl_k()
    w.fill("Jump search", "The Sine Suite")
    selected_album(w, until)
    w.key(ENTER)
    w.node("Play album")
    for _ in range(4):
        w.click("Patina Test Ensemble")
        w.session.ctrl_k()
        w.node("Jump search", ("entry",))
        w.click("Close Jump")
        w.absent("Jump search", ("entry",))
        w.node("Play all")
        w.click("Back")
        w.node("Play album")
    print("PASS four Album → Artist → Jump cycles with AT-SPI active", flush=True)


def missing_cover(w, config):
    """Request one missing local cover from both Jump and Album detail."""
    from interactions import ENTER, SERVER, until

    w.click("close")
    w.app.wait(15)
    with sqlite3.connect(config / "library.sqlite") as db:
        assert db.execute("SELECT address FROM servers").fetchone()[0].rstrip("/") == SERVER
        assert db.execute(
            "UPDATE items SET cover='missing-proof-cover' WHERE kind='album' AND title='The Sine Suite'"
        ).rowcount == 1
    w.session.env["PATINA_LOG"] += ",pp_subsonic=info"
    w.start()
    w.playback(True)
    native_log = w.session.profile / "native.log"

    def requests():
        return [line for line in native_log.read_text().splitlines()
                if 'endpoint="getCoverArt"' in line and re.search(r"\bbytes=185\b", line)]

    for _ in range(3):
        w.session.ctrl_k()
        w.fill("Jump search", "The Sine Suite")
        selected_album(w, until)
        w.key(ENTER)
        w.node("Play album")
        w.click("Back")
    assert len(until(requests, "Missing cover never reached the local server")) == 1, requests()
    print("PASS repeated Jump/detail visits produced one 185-byte getCoverArt miss", flush=True)


def selected_album(w, until):
    def selected():
        return any(
            role == "list item" and label.startswith("The Sine Suite · Album · ")
            and node.get_state_set().contains(Atspi.StateType.SELECTED)
            for label, role, node in w.session.nodes()
        )

    until(selected, "Jump did not select The Sine Suite")


def hidden_play_badge(w):
    """Start the press before the hover-only playback button fades in."""
    from interactions import until

    def badge():
        sidebar(w, "Albums")
        w.click("Grid", ("radio button",))
        w.fill("Filter albums", "The Sine Suite")
        tile = w.node(lambda label: label.startswith("The Sine Suite · "), ("button", "list item"), region=lambda r: r.x >= 232, timeout=30)
        box = w.rect(tile)
        # The badge is 32px square and inset 8px from the lower-left art corner.
        return box.x + 24, box.y + box.width - 24

    x, y = badge()
    start = (120, int(y))
    w.point(*start)
    time.sleep(0.2)
    offset = trace_path(w).stat().st_size
    w.input(f"move {round(x - start[0])} 0")
    w.button("down", hold=0.08)
    w.button("up")
    until(lambda: 'event="click"' in recent(w, offset), "Fast tile press did not land")
    w.node("Play album")
    assert 'event="redirect"' in recent(w, offset), recent(w, offset)
    x, y = badge()
    w.point(x + 60, y - 40)
    w.point(x, y)
    w.screenshot("visible-play-badge")
    offset = trace_path(w).stat().st_size
    w.click_at(x, y)
    trace = recent(w, offset)
    assert re.search(r'Play The Sine Suite · ActionSurface.*event="click"', trace), trace
    assert 'event="redirect"' not in trace, trace
    print("PASS first click opens the album and the visible play badge keeps its action", flush=True)


def visible(w, scope):
    width, height = w.dimensions()
    items = {}
    for name, role, node in w.session.nodes():
        try:
            if not name or role not in ROLES or name in WINDOW_ACTIONS or not scope(node):
                continue
            state = node.get_state_set()
            if not state.contains(Atspi.StateType.ENABLED) or not state.contains(Atspi.StateType.SHOWING):
                continue
            rect = w.rect(node)
            x, y = rect.x + rect.width // 2, rect.y + rect.height // 2
            if rect.width > 3 and rect.height > 3 and 4 <= x < width - 4 and 4 <= y < height - 4:
                # Popup rows briefly appear at the base window origin.
                frame = node
                while frame and frame.get_role_name() != "frame":
                    frame = frame.get_parent()
                if frame and not frame.get_name():
                    f = w.rect(frame)
                    if not (f.x <= x < f.x + f.width and f.y <= y < f.y + f.height):
                        continue
                items[(name, role, x, y)] = None
        except (GLib.Error, AttributeError):
            continue
    return list(items)


def in_popup(node):
    frame = node
    while frame and frame.get_role_name() != "frame":
        frame = frame.get_parent()
    return bool(frame and not frame.get_name())


def fuzz(w, only=None, playing=True):
    from interactions import ENTER, ESC, LONG_TRACK, seed_playlist, until

    rng = random.Random(SEED)
    holds = random.Random(SEED + 1)
    failures = []
    results = []
    playback_status = "Playing" if playing else "Paused"
    def viewport(node):
        rect = w.rect(node)
        return rect.x >= 232 and 46 <= rect.y < w.dimensions()[1] - 72

    w.click("maximize")
    w.library_size_is(1744, 921)

    def library_window():
        if w.lookup("Back to library"):
            w.click("Back to library")
            w.node("Jump", timeout=5)

    def goto(title, anchor):
        library_window()
        sidebar(w, title)
        w.node(anchor)

    def player():
        if not w.lookup("Back to library"):
            w.session.chord(0xFFE3, ord("n"))
        w.node("Back to library")

    def quality():
        player()
        w.click(lambda n: n.startswith("Stream quality:"))
        w.node("Close stream quality")

    def jump():
        w.session.ctrl_k()
        w.fill("Jump search", "Sine")
        w.node(lambda n: n.startswith("The Sine Suite · Album · "), ("list item",))

    def detail(kind, item, anchor):
        library_window()
        if kind == "Playlist":
            # Earlier shuffled actions can refresh the local mirror, which
            # removes the synthetic playlist because the fixture server lacks it.
            seed_playlist(w)
            sidebar(w, "Playlists")
            w.fill("Filter playlists", item)
            w.click(lambda n: n.startswith(item + " · "), ("list item",))
        else:
            w.session.ctrl_k()
            w.fill("Jump search", item)
            scope = {"Album": "Albums", "Artist": "Artists", "Genre": "Genres"}[kind]
            w.click(scope + " 1", ("radio button",))
            until(lambda: w.node(lambda n: n.startswith(f"{item} · {kind} · "), ("list item",))
                  .get_state_set().contains(Atspi.StateType.SELECTED),
                  f"Jump did not select {item} in {scope}")
            w.key(ENTER)
        w.node(anchor)

    def probe():
        library_window()
        w.node("Jump")
        w.click("Jump")
        w.node("Jump search", ("entry",), timeout=3)
        w.click("Close Jump")
        w.absent("Jump search", ("entry",))

    def tab_screen(tab):
        library_window()
        sidebar(w, "Settings")
        w.click(tab, ("page tab", "tab"))
        anchors = {
            "General": "Pick up where you stopped", "Server": "Server write permissions",
            "Playback": "Spread artists", "Appearance": "Theme mode",
            "Now Playing": "Now Playing progress style", "Shortcuts": "Jump to music or an action",
            "Styles": "Import style", "About": "Record a bug",
        }
        w.node(anchors[tab])

    def walk(title, enter, scope=viewport):
        # Snapshot every accessible actionable region currently visible on the
        # page. Revisit the page after route changes so the next click starts
        # on the same surface, then use the original screen coordinates.
        enter()
        time.sleep(0.2)
        candidates = visible(w, scope)
        assert candidates, title
        rng.shuffle(candidates)
        count = 0
        landed = 0
        for label, _, x, y in candidates:
            if w.app.poll() is not None:
                raise RuntimeError(f"Patina exited while testing {title}; inspect {w.session.profile / 'native.log'}")
            if label in {"Remove server…", "Open log folder", "Input tracing"}:
                # Separate proofs exercise the removal confirmation and trace toggle.
                # Opening the host file manager is outside this pointer walk.
                continue
            try:
                if w.mpris("PlaybackStatus") != playback_status:
                    if not w.mpris("Metadata").get("xesam:title"):
                        w.key(ESC)
                        w.play_track(LONG_TRACK)
                        enter()
                    if not playing and w.mpris("PlaybackStatus") == "Stopped":
                        w.player_method("Play")
                        until(lambda: w.mpris("PlaybackStatus") == "Playing",
                              "Could not restart the stopped queue")
                    if w.mpris("PlaybackStatus") != playback_status:
                        w.player_method("Play" if playing else "Pause")
                    until(lambda: w.mpris("PlaybackStatus") == playback_status,
                          f"Could not restore {playback_status.lower()} playback")
                offset = trace_path(w).stat().st_size
                w.click_at(x, y, hold=holds.uniform(0.08, 0.15))

                def delivered():
                    log = recent(w, offset)
                    return log if 'event="press"' in log and 'event="release"' in log else None

                log = until(delivered, f"Missing pointer trace for {label} at {(x, y)}", timeout=3)
                count += 1
                deliveries = TRACE_RE.findall(log)
                if any("accepted=true" in detail and kind in {"press", "release", "click"}
                       for detail, kind in deliveries):
                    landed += 1
                transitions = [
                    kind for detail, kind in deliveries
                    if not detail.startswith("Tooltip")
                ]
                if "overlay-open" in transitions:
                    w.key(ESC)
                if ("navigate" in transitions
                        or title in {"Quality", "Jump", "Queue"} and "overlay-close" in transitions):
                    if ("Now Playing", "navigate") in deliveries and title != "Now Playing":
                        # The route trace can arrive before AT-SPI replaces the
                        # compact shell with the expanded player's controls.
                        w.node("Back to library")
                    enter()
            except (AssertionError, GLib.Error) as error:
                failures.append((title, label, str(error)[-2500:]))
                print(f"FUZZ miss {title} / {label}: {str(error).splitlines()[-1:]}", flush=True)
        # An outside click is allowed to dismiss a still-open modal popup.
        # Prove the very next known physical click after dismissal is delivered.
        w.key(ESC)
        if w.lookup("Jump search", ("entry",)):
            w.key(ESC)
        probe()
        results.append((title, len(candidates), count, landed))
        print(f"FUZZ {title}: {count}/{len(candidates)} region clicks, {landed} acknowledged, next click passed", flush=True)

    surfaces = [
        (title, lambda t=title, a=anchor: goto(t, a), viewport)
        for title, anchor in (
            ("Home", "Recently added"), ("Albums", "Filter albums"),
            ("Artists", "Filter artists"), ("Album artists", "Filter album artists"),
            ("Genres", "Filter genres"), ("Playlists", "Filter playlists"),
            ("Tracks", "Filter tracks"),
        )
    ]
    surfaces += [
        (title, lambda k=title, i=item, a=anchor: detail(k, i, a), viewport)
        for title, item, anchor in (
            ("Album", "The Sine Suite", "Play album"),
            ("Artist", "Patina Test Ensemble", "Play all"),
            ("Genre", "Ambient", "Filter albums"),
            ("Playlist", "Interaction fixture", "Play playlist"),
        )
    ]
    surfaces += [
        ("Settings " + tab, lambda tab=tab: tab_screen(tab), viewport)
        for tab in ("General", "Server", "Playback", "Appearance", "Now Playing", "Shortcuts", "Styles", "About")
    ]
    rng.shuffle(surfaces)
    def queue():
        library_window()
        sidebar(w, "Home")
        if not w.lookup("Close queue"):
            w.click("Toggle queue")
        w.node("Close queue")

    surfaces += [
        ("Now Playing", player, lambda _: True),
        ("Quality", quality, in_popup),
        ("Queue", queue, lambda n: w.rect(n).x >= w.dimensions()[0] - 320 and viewport(n)),
        ("Jump", jump, in_popup),
        ("Transport", lambda: goto("Home", "Recently added"),
         lambda n: w.rect(n).y >= w.dimensions()[1] - 72),
    ]
    if only:
        surfaces = [surface for surface in surfaces if surface[0] == only]
        assert surfaces, f"Unknown fuzz surface {only}"
    for title, enter, scope in surfaces:
        try:
            walk(title, enter, scope)
        except (AssertionError, GLib.Error) as error:
            failures.append((title, str(error)))
            print(f"FUZZ failed {title}: {error}", flush=True)
            w.key(ESC)
    assert not failures, failures
    clicks = sum(count for _, _, count, _ in results)
    acknowledged = sum(landed for _, _, _, landed in results)
    assert acknowledged >= (1 if only else 80), results
    print(f"PASS randomised input {playback_status.lower()} seed={SEED} surfaces={len(results)} clicks={clicks} acknowledged={acknowledged}", flush=True)

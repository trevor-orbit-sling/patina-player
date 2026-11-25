#!/usr/bin/python3
"""Run only via app/proof/tools/headless.sh. Use a fresh private player profile and the dev server."""

import json
import os
import sys
import subprocess as sp
import time
import zipfile
from pathlib import Path
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from session import Atspi, ROOT, Session


class SettingsSession(Session):
    def press(self, name):
        try:
            return super().press(name)
        except RuntimeError:
            # Some AccessKit/AT-SPI versions temporarily omit Action on a new node.
            # Exercise the pointer path on the same private compositor in that case.
            node = next(
                (
                    node
                    for label, role, node in self.nodes()
                    if label == name
                    and role in {"button", "toggle button", "list item", "page tab"}
                ),
                None,
            )
            if node is None:
                raise
            rect = node.get_component_iface().get_extents(Atspi.CoordType.SCREEN)
            if rect.width <= 0 or rect.height <= 0:
                raise
            self.remote_call(
                "NotifyPointerMotionRelative", "(dd)", (-16000.0, -16000.0)
            )
            self.remote_call(
                "NotifyPointerMotionRelative",
                "(dd)",
                (float(rect.x + rect.width / 2), float(rect.y + rect.height / 2)),
            )
            for pressed in [True, False]:
                self.remote_call("NotifyPointerButton", "(ib)", (272, pressed))
            time.sleep(0.2)


OUT = Path(__file__).resolve().parent
s = SettingsSession(os.getenv("PP_SETTINGS_PROFILE", "settings-" + str(os.getpid())))
config = Path(s.env["PATINA_CONFIG_DIR"])
config.mkdir(exist_ok=True)
s.env["PATINA_BUTTON_LAYOUT"] = ":minimize,maximize,close"
binary = ROOT / "target/debug/patina-player-native"
pages = {
    "General": "Start-up",
    "Playback": "Play through",
    "Now Playing": "Progress bars",
    "Shortcuts": "Navigation",
    "About": "Report a problem",
    "Styles": "Import style",
}


def wait_for(check, what, timeout=12):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        try:
            if check():
                return
        except (FileNotFoundError, KeyError, json.JSONDecodeError):
            pass
        time.sleep(0.15)
    s.capture(s.profile / "failure.png")
    print(
        "Visible after timeout",
        [
            (n[:90], k)
            for n, k, _ in s.nodes()
            if n and k in ("label", "entry", "button")
        ][-40:],
        flush=True,
    )
    raise RuntimeError(what)


def tap(key):
    s.key(key, True)
    s.key(key, False)


def shot(name, w, h):
    path = OUT / f"{name}-{w}x{h}.png"
    stage = s.profile / "frame.png"
    r = s.find("Patina Player", "frame").get_component_iface().get_extents(0)
    assert (r.width, r.height) == (w, h), (r.width, r.height, w, h)
    s.capture(stage)
    with Image.open(stage) as image:
        image.crop((0, 0, w, h)).save(path)
    print(path.name, "host load", os.getloadavg(), flush=True)


def appearance():
    if not any(n == "Theme mode" for n, _, _ in s.nodes()):
        s.press("Appearance")
    s.find("Theme mode")


def tab(name):
    s.press(name)
    s.find(pages[name])


def onboarding():
    s.press("Get started")
    s.fill("Server address", "http://127.0.0.1:4533")
    s.fill("Username", "admin")
    s.fill("Password or API key", "patina-dev-only")
    s.press("Allow plain HTTP")
    s.press("Test connection")
    time.sleep(0.5)
    s.press("Connect")
    s.find("Sync your library", timeout=25)
    wait_for(
        lambda: any(
            n.startswith("Continue") and k == "button" for n, k, _ in s.nodes()
        ),
        "sync step",
    )
    s.press(
        next(n for n, k, _ in s.nodes() if n.startswith("Continue") and k == "button")
    )
    s.press("Open Home")


def toggle_overlay():
    tap(0xFFE1)
    for code, down in [
        (29, True),
        (42, True),
        (32, True),
        (32, False),
        (42, False),
        (29, False),
    ]:
        s.remote_call("NotifyKeyboardKeycode", "(ub)", (code, down))
        time.sleep(0.04)


def fill_and_check(name, text):
    for _ in range(3):
        s.fill(name, text)
        s.chord(0xFFE3, ord("a"))
        s.chord(0xFFE3, ord("c"))
        result = sp.run(
            ["wl-paste", "--no-newline"],
            env=s.env,
            timeout=5,
            capture_output=True,
            text=True,
        )
        if result.stdout == text:
            tap(0xFF57)
            return
    raise RuntimeError("Keyboard did not fill " + name)


def focused():
    return [
        (n, k)
        for n, k, node in s.nodes()
        if node.get_state_set().contains(Atspi.StateType.FOCUSED)
    ]


def keyboard(name):
    # Enter the page from the tab strip. Read-only pages continue to the transport.
    tap(0xFF09)
    time.sleep(0.15)
    keys = focused()
    print("Keyboard", name, keys, flush=True)
    assert keys, name


def reveal(name):
    for _ in range(90):
        if any(n == name for n, _, _ in s.nodes()):
            return
        tap(0xFF09)
        time.sleep(0.06)
    raise RuntimeError("Keyboard could not reach " + name)


def data(name):
    return json.loads((config / (name + ".json")).read_text())


def state_checks(w, h):
    tab("General")
    tap(0xFF57)
    s.find("Report a problem")
    tap(0xFF50)
    s.find("Start-up")
    tap(0xFF53)
    tap(0xFF51)
    s.find("Start-up")
    shot("keyboard-tabs", w, h)
    s.press("Pick up where you stopped")
    wait_for(lambda: data("prefs")["restoreQueue"] is False, "queue restore")
    s.press("Keep playing when the window is closed")
    wait_for(lambda: data("prefs")["closeToBackground"], "close behaviour")
    s.press("512 MB")
    wait_for(lambda: data("prefs")["audioCacheMb"] == 512, "cache limit")
    prefs = config / "prefs.json"
    saved = config / "proof-backup-prefs.json"
    prefs.rename(saved)
    prefs.mkdir()
    try:
        s.press("Pick up where you stopped")
        s.find("Could not save the settings.")
        shot("save-error", w, h)
        s.press("Dismiss")
    finally:
        prefs.rmdir()
        saved.rename(prefs)
    assert data("prefs")["restoreQueue"] is False
    s.press("Clear cache…")
    shot("confirm-clear", w, h)
    s.press("Keep")
    s.press("Clear cache…")
    s.press("Clear")
    s.find("Cache cleared.")
    shot("cache-toast", w, h)
    s.press("Dismiss")
    before = (
        json.loads((config / "desktop.json").read_text())["notifications"]
        if (config / "desktop.json").exists()
        else False
    )
    s.press("Notify when the track changes")
    wait_for(
        lambda: (
            json.loads((config / "desktop.json").read_text()).get("notifications")
            != before
        ),
        "notification preference",
    )
    tab("Now Playing")
    s.press("Show spectrum")
    wait_for(lambda: data("views")["ui"]["spectrum"]["on"] in (True, False), "spectrum")
    s.press("Bar")
    wait_for(lambda: data("prefs")["progressTransport"] == "bar", "transport progress")
    bars = [
        node
        for name, kind, node in s.nodes()
        if name == "Bar" and kind == "radio button"
    ]
    assert len(bars) == 2 and bars[1].get_action_iface().do_action(0)
    wait_for(lambda: data("prefs")["progressNowPlaying"] == "bar", "expanded progress")
    s.press("Immersive")
    wait_for(
        lambda: (
            json.loads((config / "views.json").read_text())["ui"]["lyrics"]["layout"]
            == "immersive"
        ),
        "lyrics preference",
    )
    tab("Playback")
    s.press("Per track")
    wait_for(lambda: data("prefs")["gainMode"] == "track", "ReplayGain mode")
    for name, key in [
        ("Preamp", "gainPreampDb"),
        ("Tracks without tags", "gainFallbackDb"),
    ]:
        slider = s.find(name, "slider")
        assert slider.get_component_iface().grab_focus()
        tap(0xFF53)
        wait_for(lambda: data("prefs")[key] == 0.5, name)
    s.press("Prevent clipping")
    wait_for(lambda: not data("prefs")["gainPreventClipping"], "clip prevention")
    s.press("patina_native_proof Audio/Sink sink")
    wait_for(
        lambda: bool(data("views")["ui"]["output"]["id"]), "selected PipeWire output"
    )
    s.press("Per album")
    wait_for(
        lambda: any(
            v["replay_gain"] == "Album"
            for k, v in data("views")["audio.deviceProfiles"].items()
            if k
        ),
        "output-specific ReplayGain",
    )
    s.press("System default")
    wait_for(
        lambda: data("views")["ui"]["output"]["id"] is None, "default output restored"
    )
    reveal("Convert on the server")
    wait_for(
        lambda: (
            s.find("Convert on the server")
            .get_state_set()
            .contains(Atspi.StateType.ENABLED)
        ),
        "quality probe",
        timeout=30,
    )
    s.press("Convert on the server")
    reveal("256")
    s.press("256")
    wait_for(
        lambda: any(
            v.get("maxBitRate") == 256 for v in data("prefs")["transcode"].values()
        ),
        "per-server quality",
    )
    shot("quality", w, h)
    for name, key in [
        ("Crossfade", None),
        ("Fade on play", "play_ms"),
        ("Fade on pause", "pause_ms"),
        ("Fade on seek", "seek_ms"),
    ]:
        reveal(name)
        slider = s.find(name, "slider")
        assert slider.get_component_iface().grab_focus()
        tap(0xFF57)
        wait_for(
            lambda: (
                (
                    data("views")["audio.deviceProfiles"][""]["crossfade"][
                        "duration_ms"
                    ]
                    if key is None
                    else data("views")["audio.deviceProfiles"][""]["transport_fades"][
                        key
                    ]
                )
                == 10000
            ),
            name,
        )
    reveal("Smart fades")
    s.press("Smart fades")
    wait_for(
        lambda: "crossfade" in data("views")["audio.deviceProfiles"][""], "smart fades"
    )
    shot("fades", w, h)
    reveal("Add band")
    s.press("Add band")
    s.find("Band 1")
    eq = s.profile / "test-autoeq.txt"
    eq.write_text("Preamp: -4 dB\nFilter 1: ON PK Fc 350 Hz Gain 3 dB Q 1.5\n")
    reveal("AutoEQ file")
    s.fill("AutoEQ file", str(eq))
    s.press("Import AutoEQ")
    s.find("AutoEQ profile imported.")
    shot("equalizer", w, h)
    s.press("Dismiss")
    wait_for(
        lambda: (
            json.loads((config / "views.json").read_text())["audio.deviceProfiles"][""][
                "dsp"
            ]["eq"][0]["frequency_hz"]
            == 350
        ),
        "imported EQ",
    )
    about_and_styles(w, h)


def about_and_styles(w, h):
    tap(0xFFE1)
    time.sleep(0.2)
    logfile = Path(s.env["XDG_STATE_HOME"]) / "patina-player/logs/patina.log"
    with logfile.open("a") as log:
        for i in range(230):
            log.write(f"proof-{i:03} 音楽🎹 " + "録音" * 36 + " token=proof-sentinel\n")
    tab("About")
    s.press("Copy diagnostics")
    s.find("Diagnostics copied.")
    copied = sp.check_output(
        ["wl-paste", "--no-newline"], env=s.env, timeout=5, text=True
    )
    assert (
        "Patina Player diagnostics" in copied
        and "Last 200 log lines" in copied
        and "patina-dev-only" not in copied
    )
    assert (
        "proof-229" in copied
        and "proof-000" not in copied
        and "proof-sentinel" not in copied
    )
    assert len(copied.split("Last 200 log lines\n", 1)[1].splitlines()) == 200
    s.press("Dismiss")
    s.press("Export debug bundle…")
    downloads = Path(s.env["HOME"]) / "Downloads"
    downloads.mkdir(exist_ok=True)
    bundle = downloads / "patina-debug.zip"
    if bundle.exists():
        bundle.rename(downloads / f"prior-{os.getpid()}.zip")
    s.find("Save debug bundle as", timeout=30)
    s.press("Export")
    wait_for(bundle.is_file, "diagnostics export", timeout=30)
    with zipfile.ZipFile(bundle) as z:
        assert "diagnostics.json" in z.namelist()
        assert all(
            b"patina-dev-only" not in z.read(n) and b"proof-sentinel" not in z.read(n)
            for n in z.namelist()
        )
    s.press("Dismiss")
    reveal("Open log folder")
    s.press("Open log folder")
    wait_for(lambda: (s.profile / "opened-folder").is_file(), "folder handler")
    assert (
        Path((s.profile / "opened-folder").read_text().strip())
        == Path(s.env["XDG_STATE_HOME"]) / "patina-player/logs"
    )
    tab("Styles")
    s.fill("Style file", str(s.profile / "absent.json"))
    s.press("Review style")
    wait_for(lambda: any("No such file" in n for n, _, _ in s.nodes()), "import error")
    shot("style-error", w, h)
    sample = ROOT / "crates/pp-styles/tests/fixtures"
    s.fill("Style file", str(sample / "legacy-player.json"))
    s.press("Review style")
    s.find("Workshop radio")
    shot("conversion-report", w, h)
    reveal("Apply style")
    s.press("Apply style")
    s.find("Style applied.")
    s.press("Dismiss")
    target = Path(s.env["HOME"]) / f"roundtrip-{os.getpid()}.json"
    reveal("Export style as")
    fill_and_check("Export style as", "~/" + target.name)
    reveal("Export style")
    s.press("Export style")
    wait_for(target.is_file, "style export")
    assert json.loads(target.read_text())["metadata"]["name"] == "Workshop radio"
    s.press("Dismiss")
    value = json.loads((sample / "native.json").read_text())
    value["metadata"]["name"] = "図書館 🎹 " + ("Midnight録音🎼 " * 13).strip()
    fixture = s.profile / "long.patina-style"
    fixture.write_text(json.dumps(value))
    tab("General")
    tab("Styles")
    s.fill("Style file", str(fixture))
    s.press("Review style")
    s.find(value["metadata"]["name"])
    shot("long-style-name", w, h)
    print(
        "General, lyrics, ReplayGain, AutoEQ, diagnostics ZIP, both style formats and export exercised",
        flush=True,
    )


def output_write_failure(w, h):
    tab("Playback")
    s.press("patina_native_proof Audio/Sink sink")
    wait_for(lambda: bool(data("views")["ui"]["output"]["id"]), "named output")
    old = data("views")["ui"]["output"]
    views = config / "views.json"
    backup = config / "views-proof-backup.json"
    views.rename(backup)
    views.mkdir()
    try:
        s.press("System default")
        s.find("Could not save the view settings.")
        shot("output-save-error", w, h)
    finally:
        views.rmdir()
        backup.rename(views)
    s.press("Dismiss")
    assert data("views")["ui"]["output"] == old
    s.press("System default")
    wait_for(lambda: data("views")["ui"]["output"]["id"] is None, "successful retry")
    print(
        "Restored previous output preference after failed save; retry succeeded.",
        flush=True,
    )


def live_quality(w, h):
    s.press("Home")
    s.find("Recently added", timeout=180)
    album = next(
        node
        for n, k, node in s.nodes()
        if k == "button" and " · " in n and "127.0.0.1" not in n
    )
    assert album.get_component_iface().grab_focus()
    s.press("Play " + album.get_name().split(" · ")[0])
    s.press("Pause")
    s.press("Settings")
    tab("Playback")
    reveal("Original")
    wait_for(
        lambda: (
            s.find("Convert on the server")
            .get_state_set()
            .contains(Atspi.StateType.ENABLED)
        ),
        "quality formats",
        timeout=30,
    )
    initial_conversion = (config / "prefs.json").exists() and bool(
        data("prefs").get("transcode")
    )
    first, second = (
        ("Original", "Convert on the server")
        if initial_conversion
        else ("Convert on the server", "Original")
    )
    s.press(first)
    reveal("This song now")
    shot("quality-playing", w, h)
    s.press("This song now")
    s.find("Switched this song to the new quality.")
    s.press("Dismiss")
    reveal(second)
    s.press(second)
    reveal("From the next song")
    s.press("From the next song")
    s.find("The new quality starts with the next song.")
    s.press("Dismiss")
    tab("About")
    s.press("Copy diagnostics")
    copied = sp.check_output(
        ["wl-paste", "--no-newline"], env=s.env, timeout=5, text=True
    )
    assert "Stream: Nothing is playing" not in copied
    print(
        "Live dev stream: paused row accepted immediate and deferred quality changes",
        flush=True,
    )


def sync_failure(w, h):
    # Removing only this proof's private Secret Service forces a real reconnect failure.
    keyring = next(proc for proc in s.processes if "oo7-daemon" in str(proc.args))
    keyring.terminate()
    keyring.wait(timeout=5)
    p = s.start([binary], "settings-offline-keyring")
    s.find("Jump", timeout=75)
    s.press("Settings")
    tab("About")
    s.press("Refresh diagnostics")
    wait_for(
        lambda: any(n.startswith("Stopped ·") for n, _, _ in s.nodes()),
        "real sync error",
    )
    shot("sync-error", w, h)
    s.press("Copy diagnostics")
    copied = sp.check_output(
        ["wl-paste", "--no-newline"], env=s.env, timeout=5, text=True
    )
    assert "Last sync: Stopped" in copied and "patina-dev-only" not in copied
    print(
        next(line for line in copied.splitlines() if line.startswith("Last sync:")),
        flush=True,
    )
    s.press("close")
    p.wait(10)


try:
    handlers = s.profile / "bin"
    handlers.mkdir(exist_ok=True)
    opener = handlers / "xdg-open"
    opener.write_text('#!/bin/sh\nprintf "%s\\n" "$1" > "$PP_OPENED_FOLDER"\n')
    opener.chmod(0o700)
    s.env.update(
        PATH=str(handlers) + os.pathsep + s.env["PATH"],
        PP_OPENED_FOLDER=str(s.profile / "opened-folder"),
    )
    s.prepare()
    for w, h in [tuple(map(int, os.environ["PP_HEADLESS_SIZE"].split("x")))]:
        (config / "window.json").write_text(
            json.dumps(
                dict(
                    width=w,
                    height=h,
                    maximised=False,
                    x=None,
                    y=None,
                    sidebar_width=232,
                    queue_width=320,
                )
            )
        )
        p = s.start([binary], f"settings-{w}")
        s.find("Patina Player", "frame", timeout=25)
        wait_for(
            lambda: any(n in {"Jump", "Get started"} for n, _, _ in s.nodes()),
            "shell bootstrap",
            timeout=75,
        )
        if any(n == "Get started" for n, _, _ in s.nodes()):
            onboarding()
        s.find("Jump")
        rect = s.find("Patina Player", "frame").get_component_iface().get_extents(0)
        if (rect.width, rect.height) != (w, h):
            s.press("maximize")
            time.sleep(0.45)
        s.press("Settings")
        modes = (
            () if os.getenv("PP_SETTINGS_STATES_ONLY") else ("Light", "Dark", "Black")
        )
        for mode in modes:
            appearance()
            s.press(mode)
            time.sleep(0.45)
            for name in pages:
                tab(name)
                if name == "About":
                    s.find("Slint")
                time.sleep(0.25)
                if mode == "Light":
                    keyboard(name)
                shot(name.lower().replace(" ", "-") + "-" + mode.lower(), w, h)
            toggle_overlay()
            s.find("Frames")
            time.sleep(1.1)
            shot("overlay-" + mode.lower(), w, h)
            s.find("Hide developer overlay")
            s.press("Hide developer overlay")
        for mode in modes:
            appearance()
            s.press(mode)
            tab("General")
            s.press("Clear cache…")
            s.press("Clear")
            s.find("Cache cleared.")
            shot("toast-" + mode.lower(), w, h)
            s.press("Dismiss")
            tab("Styles")
            s.fill(
                "Style file",
                str(ROOT / "crates/pp-styles/tests/fixtures/legacy-player.json"),
            )
            s.press("Review style")
            s.find("Workshop radio")
            shot("report-" + mode.lower(), w, h)
        if os.getenv("PP_SETTINGS_OUTPUT_FAULT"):
            output_write_failure(w, h)
        elif os.getenv("PP_SETTINGS_FILES_ONLY"):
            about_and_styles(w, h)
        elif os.getenv("PP_SETTINGS_LIVE"):
            live_quality(w, h)
        elif w == 1280:
            state_checks(w, h)
        s.press("close")
        p.wait(10)
        if os.getenv("PP_SETTINGS_LIVE"):
            sync_failure(w, h)
finally:
    s.close()

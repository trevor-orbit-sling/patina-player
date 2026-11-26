"""Capture the cover grow, reverse and interruption with private playback active."""

import argparse
import json
import os
import re
import sqlite3
import subprocess
import sys
import time
from pathlib import Path

from frames import monitor_refresh, record, strip, timing

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parent), str(HERE.parent / "now-playing")]
from interactions import GLib, SERVER, Session, Walk, onboard, prepare_queue, until
from performance_fixture import seed


def thumbnail(walk):
    return walk.node("Open Now Playing", ("button",), region=lambda r: r.y > 700)


def cover(walk):
    return walk.node(
        lambda label: label in ("Hide lyrics", "Show lyrics"),
        ("button",),
        region=lambda r: r.width > 180 and r.height > 180,
    )


def tap(walk):
    walk.input("down 272")
    time.sleep(0.018)
    walk.input("up 272")


def open_from_transport(walk):
    walk.point(*walk.coordinates(thumbnail(walk)))
    tap(walk)


def close(walk):
    walk.input("key 1")  # Escape
    thumbnail(walk)


def collapse_button(walk):
    return walk.node("Back to library", ("button",), region=lambda r: r.y < 40)



def select_theme(walk, mode):
    walk.click("Settings", ("list item",))
    walk.click("Appearance", ("page tab", "tab"))
    walk.click(mode)
    walk.checked(mode, True)
    walk.click("Home", ("list item",))


def check_midflight(walk):
    open_from_transport(walk)
    cover(walk)
    mute = walk.coordinates(walk.node("Mute", ("button",), region=lambda r: r.y < 840))
    close(walk)
    walk.point(*walk.coordinates(thumbnail(walk)))
    source = walk.position
    tap(walk)
    start = time.monotonic()
    # The deferred navigation callback and the Wayland frame can batch a
    # second press ahead of the route change. Aim for the middle of the glide.
    time.sleep(0.13)
    walk.input(f"move {mute[0] - source[0]} {mute[1] - source[1]}")
    time.sleep(0.012)
    tap(walk)
    ms = round((time.monotonic() - start) * 1000, 1)
    assert ms < 250, f"Second click dispatched after the transition ({ms} ms)"
    walk.node("Unmute", ("button",))
    assert walk.mpris("PlaybackStatus") == "Playing"
    print(f"PASS Now Playing accepted the playback mute click at +{ms} ms", flush=True)
    walk.click("Unmute")
    close(walk)
    return ms


def check_reversal(walk, output):
    thumb = walk.coordinates(thumbnail(walk))
    open_from_transport(walk)
    cover(walk)
    collapse = walk.coordinates(collapse_button(walk))
    close(walk)
    walk.point(*thumb)
    log = walk.session.profile / "state/patina-player/logs/patina.log"
    offset = log.stat().st_size

    def move_to(start, end):
        walk.input(f"move {end[0] - start[0]} {end[1] - start[1]}")
        time.sleep(0.017)

    def reverse():
        with log.open() as trace:
            trace.seek(offset)

            def wait_for_route(name):
                return until(
                    lambda: f'{name} event="navigate"' in trace.read(),
                    f"Missing {name} while reversing the cover",
                    timeout=2,
                )

            tap(walk)
            wait_for_route("Now Playing")
            move_to(thumb, collapse)
            tap(walk)
            wait_for_route("Home")
            move_to(collapse, thumb)
            tap(walk)

    frames = record(walk.session, reverse, tail=0.50)
    def landed():
        with log.open("rb") as trace:
            trace.seek(offset)
            events = re.findall(
                r'(Open Now Playing|Back to library) · ActionSurface accepted=true +event="click"',
                trace.read().decode(errors="replace"),
            )
        return events == ["Open Now Playing", "Back to library", "Open Now Playing"]

    until(landed, "Pointer open → collapse → reopen did not reach all three controls")
    cover(walk)
    assert walk.mpris("PlaybackStatus") == "Playing"
    strip(frames, output / "now-playing-reversal.webp", (-12, 80, 145, 230, 300, 390, frames[-1][0]))
    close(walk)
    print("PASS Pointer collapse and reopen dispatched during active cover motion", flush=True)


def keyboard_open(session):
    for sym, down in ((0xFFE3, True), (ord("n"), True), (ord("n"), False), (0xFFE3, False)):
        session.key(sym, down)


def reduced_motion(session, reduced):
    subprocess.run(
        ["gsettings", "set", "org.gnome.desktop.interface", "enable-animations", "false" if reduced else "true"],
        env=session.env, check=True,
    )
    time.sleep(2.4)  # The native GTK preference bridge polls every two seconds.


def wait_for_low_load():
    deadline = time.monotonic() + 600
    while os.getloadavg()[0] >= 8:
        assert time.monotonic() < deadline, "CPU load stayed at or above 8"
        time.sleep(10)


def quiet_a11y():
    def a11y_warning(domain, level, message):
        # Fedora's registry logs these two warnings for normal Slint tree changes.
        if not message.removeprefix("AT-SPI: ").startswith(
            ("AddAccessible with unknown signature", "Unknown signature so for RemoveAccessible")
        ):
            GLib.log_default_handler(domain, level, message, None)

    GLib.log_set_handler("atspi", GLib.LogLevelFlags.LEVEL_WARNING, a11y_warning)


def capture(walk, trigger, path):
    load_before = os.getloadavg()[0]
    frames = record(walk.session, trigger, tail=0.55)
    load_after = os.getloadavg()[0]
    strip(frames, path, (-20, 52, 103, 165, 242, frames[-1][0]))
    sample = {
        **timing(frames, 250),
        "oneMinuteLoad": [load_before, load_after],
        "timingAccepted": max(load_before, load_after) < 8,
        "rawSampleTimesMs": [round(frame[0], 1) for frame in frames],
    }
    print(path.name, sample, flush=True)
    return sample


def main():
    quiet_a11y()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--replay", help="Reuse a private interaction proof profile")
    args = parser.parse_args()
    session = Session(args.replay or "now-playing-motion-" + Path(os.environ["XDG_RUNTIME_DIR"]).name)
    config = session.profile / "config/player"
    if args.replay:
        with sqlite3.connect(config / "library.sqlite") as db:
            assert {row[0].rstrip("/") for row in db.execute("SELECT address FROM servers")} == {SERVER}
    session.env["GSETTINGS_BACKEND"] = "keyfile"
    session.env["PATINA_DEBUG_INPUT"] = "1"
    try:
        session.prepare()
        walk = Walk(session, args.binary.resolve())
        walk.start()
        if not args.replay:
            onboard(walk)
        prepare_queue(walk, config, size=(1744, 921), replay=bool(args.replay))
        walk.app.terminate()
        walk.app.wait(15)
        seed(session)
        views = config / "views.json"
        data = json.loads(views.read_text())
        data["ui"].pop("lyrics", None)  # Use the default large cover on replay.
        data["ui"].update(spectrum={"on": False}, nowPlaying={"movingBackground": False})
        views.write_text(json.dumps(data))
        reduced_motion(session, False)
        walk.start()
        walk.playing("Spectrum proof noise")
        walk.loop_mode("Track")
        walk.playback(True)
        args.output.mkdir(parents=True, exist_ok=True)
        result = {"monitorHz": monitor_refresh(session), "trials": {}}
        for name in ("light", "dark", "keyboard", "reduced"):
            if name in ("light", "dark"):
                select_theme(walk, name.capitalize())
            elif name == "reduced":
                reduced_motion(session, True)
            wait_for_low_load()
            walk.point(*walk.coordinates(thumbnail(walk)))
            time.sleep(0.2)
            if name != "keyboard":
                walk.input("down 272")
            opened = capture(
                walk,
                lambda: keyboard_open(session) if name == "keyboard" else walk.input("up 272"),
                args.output / f"now-playing-{name}.webp",
            )
            cover(walk)
            assert walk.mpris("PlaybackStatus") == "Playing"
            assert walk.mpris("Metadata")["xesam:title"] == "Spectrum proof noise"
            if name == "reduced":
                walk.node("Spectrum is off because reduced motion is enabled", ("button",))
            wait_for_low_load()
            if name != "keyboard":
                walk.point(*walk.coordinates(collapse_button(walk)))
                walk.input("down 272")
            collapsed = capture(
                walk,
                lambda: walk.input("key 1") if name == "keyboard" else walk.input("up 272"),
                args.output / f"now-playing-collapse-{name}.webp",
            )
            thumbnail(walk)
            result["trials"][name] = {"open": opened, "collapse": collapsed}
        reduced_motion(session, False)
        wait_for_low_load()
        load_before = os.getloadavg()[0]
        result["midFlightInputMs"] = check_midflight(walk)
        result["midFlightOneMinuteLoad"] = [load_before, os.getloadavg()[0]]
        wait_for_low_load()
        check_reversal(walk, args.output)
        output = args.output / "now-playing-timing.json"
        output.write_text(json.dumps(result, indent=2) + "\n")
    finally:
        session.close()


if __name__ == "__main__":
    main()

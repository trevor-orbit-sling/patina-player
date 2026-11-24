"""Prove real playback against the local Navidrome fixture in a private compositor.

PP_HEADLESS_AUDIO=1 app/proof/tools/headless.sh uv run --with selenium --with pillow \
    python app/proof/tools/ui_playback.py
"""
from array import array
from contextlib import contextmanager
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import time

from selenium.webdriver.common.by import By

from ui_common import BINARY, app, go, js, scratch, shot, wait

SINK = os.environ["PP_PROOF_SINK"]
PROOF = Path(__file__).resolve().parents[3] / "target/polish-playback"
PROOF.mkdir(parents=True, exist_ok=True)
RATE = 48_000
MPRIS = "org.mpris.MediaPlayer2"
BUS_NAME = MPRIS + ".PatinaPlayer"
profile = scratch("pp-polish-playback-")
(profile / "data").mkdir()
os.environ["XDG_DATA_HOME"] = str(profile / "data")
config = profile / "settings"


def note(message):
    print(message, flush=True)


def call(driver, command, **args):
    return js(driver, "return window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1])", command, args)


def eventually(check, description, timeout=15):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = check()
        if value:
            return value
        time.sleep(0.05)
    raise AssertionError(f"Timed out waiting for {description}")


def select(driver, selector, value):
    wait(driver, "return !!document.querySelector(arguments[0])", 10, selector)
    js(driver, """
        const select = document.querySelector(arguments[0]);
        select.value = arguments[1];
        if (select.value !== arguments[1]) throw Error('Missing option ' + arguments[1]);
        select.dispatchEvent(new Event('change', {bubbles: true}));
    """, selector, value)


def switch(driver, label):
    driver.find_element(By.CSS_SELECTOR, f"[role=switch][aria-labelledby='{label}']").click()


def playing_at(driver, seconds):
    state = call(driver, "player_state")
    return state if state["status"] == "playing" and state["positionSecs"] >= seconds else None


def mpris(method, *args):
    return subprocess.run(
        ["gdbus", "call", "--session", "--dest", BUS_NAME, "--object-path", "/org/mpris/MediaPlayer2",
         "--method", method, *args],
        capture_output=True, text=True, timeout=5,
    )


def mpris_property(interface, name):
    return mpris("org.freedesktop.DBus.Properties.Get", interface, name).stdout.strip()


def close_window(driver):
    js(driver, "document.querySelector('button[aria-label=Close]').click()")


@contextmanager
def record(name):
    path = PROOF / f"{name}.f32"
    with path.open("wb") as output:
        with subprocess.Popen(
            ["pw-record", "--target", SINK, "-P", "{ stream.capture.sink = true }",
             "--rate", str(RATE), "--channels", "2", "--format", "f32", "--raw", "-"],
            stdout=output,
        ) as capture:
            eventually(lambda: path.stat().st_size > 0 or capture.poll() is not None,
                       f"the {name} monitor capture to start")
            assert capture.poll() is None, f"could not record {SINK}"
            try:
                yield path
            finally:
                capture.terminate()
                capture.wait(timeout=5)


def level(path, offset=0):
    samples = array("f")
    samples.frombytes(path.read_bytes()[offset:])
    window = RATE // 10 * 2
    rms = sorted(math.sqrt(sum(x * x for x in samples[i:i + window]) / window)
                 for i in range(0, len(samples) - window + 1, window))
    assert len(rms) >= 8 and rms[-8] > 0.01, f"less than 0.8 s of audible fixture PCM in {path}"
    return 20 * math.log10(statistics.median(rms[-8:]))


def verify_transcode():
    pages = sorted((config / "cache/audio").glob("*-0"))
    assert len(pages) == 1, pages
    pages = pages[0].parent.glob(pages[0].name[:-1] + "*")
    stream = PROOF / "navidrome-stream.mp3"
    stream.write_bytes(b"".join(page.read_bytes()[9:]
                               for page in sorted(pages, key=lambda p: int(p.name.split("-")[1]))))
    info = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-show_entries", "stream=codec_name:format=bit_rate,duration",
        "-of", "json", str(stream),
    ]))
    assert info["streams"][0]["codec_name"] == "mp3", info
    assert abs(int(info["format"]["bit_rate"]) - 128_000) < 2_000, info
    assert float(info["format"]["duration"]) >= 5.9, info
    return info


def main():
    note(f"Real app {BINARY}; fixture profile {profile}; monitor {SINK}")
    with app(profile=profile, mock=False) as driver:
        wait(driver, "return location.pathname === '/welcome'", 15)
        server = call(driver, "server_save", input={
            "name": "Local fixture", "url": "http://127.0.0.1:4533", "username": "admin",
            "password": "patina-dev-only", "allowPlainHttp": True, "trustedFingerprint": None,
        })
        call(driver, "settings_set", key="onboarding", value={"step": "appearance", "done": True})
        status = eventually(
            lambda: (s if (s := call(driver, "library_sync_status"))["status"] in ("complete", "error") else None),
            "Navidrome fixture sync", 240,
        )
        assert status["status"] == "complete", status
        js(driver, "location.href = '/'")
        wait(driver, "return !!document.querySelector('.pp-shelf')", 20)
        tracks = call(driver, "library_tracks", request={
            "filter": {"text": "Continuous Sine Part"}, "sort": {"key": "title", "descending": False},
        })["items"]
        ids = [track["id"] for track in tracks]
        assert len(ids) == 3 and all(track["durationSecs"] >= 6 for track in tracks), tracks

        go(driver, "/settings?section=playback", 0.5)
        devices = call(driver, "player_output_devices")
        assert devices == call(driver, "player_output_devices"), devices
        assert len({d["name"] for d in devices}) == len(devices), devices
        assert len({d["id"] for d in devices}) == len(devices), devices
        output = next(d for d in devices if d["id"] and d["id"].endswith(":" + SINK))
        note(f"PASS stable and unique output labels/IDs across scans: {devices}")
        select(driver, "#p-device", output["id"])
        eventually(lambda: (call(driver, "settings_get", key="ui") or {}).get("output", {}).get("id") == output["id"],
                   "proof sink saving through Playback settings")
        select(driver, ".pp-settings select[aria-label^='Stream quality for']", "mp3:128")
        eventually(lambda: call(driver, "prefs_get")["transcode"].get(server["id"]) ==
                   {"format": "mp3", "maxBitRate": 128}, "128 kbit/s MP3 preference")
        shot(driver, "polish-playback-output.png")
        with record("mp3") as capture:
            call(driver, "player_play_now", trackIds=[ids[0]], startIndex=0)
            eventually(lambda: playing_at(driver, 4.0), "audible transcoded playback")
            eventually(lambda: call(driver, "player_state")["status"] == "stopped", "the end of the transcoded track")
        info = verify_transcode()
        note(f"PASS 128 kbit/s MP3 played at {level(capture):.2f} dBFS; actual cached response: {info}")

        select(driver, ".pp-settings select[aria-label^='Stream quality for']", "")
        eventually(lambda: not call(driver, "prefs_get")["transcode"], "original-file setting")
        with record("gain-off") as capture:
            call(driver, "player_play_now", trackIds=[ids[0]], startIndex=0)
            eventually(lambda: playing_at(driver, 2.0), "original FLAC playback")
        before = level(capture)
        driver.find_element(By.XPATH, "//*[@aria-label='Match loudness']//button[normalize-space()='Per track']").click()
        eventually(lambda: call(driver, "prefs_get")["gainMode"] == "track", "per-track ReplayGain setting")
        with record("gain-track") as capture:
            call(driver, "player_play_now", trackIds=[ids[0]], startIndex=0)
            eventually(lambda: playing_at(driver, 2.0), "ReplayGain playback")
        after = level(capture)
        assert abs(after - before - (-3.20)) <= 0.15, (before, after)
        note(f"PASS same tagged FLAC with ReplayGain off {before:.2f} dBFS, per track {after:.2f} dBFS; delta {after-before:+.2f} dB, expected −3.20 dB")
        # Keep playback on one file long enough to check continued PCM after the window hides.
        call(driver, "player_set_repeat", repeat="one")
        go(driver, "/settings?section=general", 0.5)
        assert call(driver, "prefs_get")["restoreQueue"], "queue restore should be on in a fresh profile"
        assert driver.find_element(By.CSS_SELECTOR, "[aria-labelledby=g-restore-l]").get_attribute("aria-checked") == "true"
        note("PASS fresh profiles have queue restore enabled in Settings > General")
        switch(driver, "g-close-l")
        eventually(lambda: call(driver, "prefs_get")["closeToBackground"], "close-to-background setting")
        shot(driver, "polish-general.png")
        with record("hidden") as capture:
            close_window(driver)
            eventually(lambda: not call(driver, "plugin:window|is_visible", label="main"), "hidden player window")
            offset = capture.stat().st_size
            time.sleep(1.5)
            status = mpris_property(MPRIS + ".Player", "PlaybackStatus")
            assert "Playing" in status, status
        note(f"PASS close with setting on hid the real window; MPRIS reported Playing and monitor measured {level(capture, offset):.2f} dBFS after hiding")
        raised = mpris(MPRIS + ".Raise")
        assert raised.returncode == 0, raised.stderr
        eventually(lambda: call(driver, "plugin:window|is_visible", label="main"), "MPRIS Raise to show the same window")
        note("PASS MPRIS Raise reopened the hidden window")
        # With the preference on, closing while paused exits and checkpoints the real queue and position.
        call(driver, "player_set_repeat", repeat="off")
        call(driver, "player_play_now", trackIds=ids, startIndex=1)
        eventually(lambda: playing_at(driver, 2.5), "nonzero position on queue row 2")
        call(driver, "player_pause")
        saved = call(driver, "player_state")
        assert saved["status"] == "paused" and saved["index"] == 1, saved
        close_window(driver)
        eventually(lambda: not mpris_property(MPRIS + ".Player", "PlaybackStatus"), "paused window close to quit")
        checkpoint = json.loads((config / "views.json").read_text())["session.queue"]
        assert checkpoint["ids"] == ids and checkpoint["index"] == 1, checkpoint
        assert abs(checkpoint["positionSecs"] - saved["positionSecs"]) <= 1, (checkpoint, saved)
        note(f"PASS app exited while paused with settings on and saved 3 tracks, row 2 at {checkpoint['positionSecs']:.3f} s")

    with app(profile=profile, mock=False) as driver:
        state = eventually(
            lambda: (s if (s := call(driver, "player_state"))["status"] == "paused" and s["index"] == 1 else None),
            "restored paused queue",
        )
        queue = call(driver, "player_queue")
        assert [item["track"]["id"] for item in queue] == ids, queue
        assert abs(state["positionSecs"] - saved["positionSecs"]) <= 1, state
        note(f"PASS restart restored the same 3 track IDs in order, paused on row 2 at {state['positionSecs']:.3f} s; before closing {saved['positionSecs']:.3f} s")
        go(driver, "/settings?section=general", 0.5)
        switch(driver, "g-close-l")
        eventually(lambda: not call(driver, "prefs_get")["closeToBackground"], "close-to-background off")
        call(driver, "player_play")
        eventually(lambda: playing_at(driver, state["positionSecs"] + 0.3), "continued output after restore")
        close_window(driver)
        eventually(lambda: not mpris_property(MPRIS + ".Player", "PlaybackStatus"), "playing window close to quit")
        note("PASS close with setting off quit while playing; MPRIS player disappeared")


with (profile / "oo7.log").open("w") as keyring_log:
    with subprocess.Popen(["/usr/libexec/oo7-daemon", "--login"], stdin=subprocess.PIPE,
                          stdout=keyring_log, stderr=subprocess.STDOUT) as keyring:
        keyring.stdin.write(b"proof-only-keyring\n")
        keyring.stdin.close()
        try:
            eventually(lambda: subprocess.run(
                ["gdbus", "introspect", "--session", "--dest", "org.freedesktop.secrets",
                 "--object-path", "/org/freedesktop/secrets"], capture_output=True, timeout=5,
            ).returncode == 0, "private Secret Service")
            main()
        finally:
            keyring.terminate()

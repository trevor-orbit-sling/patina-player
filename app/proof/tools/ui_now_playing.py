"""Real WebKitGTK playback proof. Run through headless.sh with PP_HEADLESS_AUDIO=1."""
from contextlib import contextmanager
import os
from pathlib import Path
import subprocess
import sys
import time

from selenium.webdriver.common.action_chains import ActionChains

from ui_common import app, js, scratch, shot, wait, Keys

HERE = Path(__file__).resolve().parents[1]
SINK = os.environ["PP_PROOF_SINK"]
WAVE = ".pp-transport [role=slider]"


def call(driver, command, **params):
    return js(driver, "return window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1])", command, params)


def eventually(check, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if value := check():
            return value
        time.sleep(0.03)
    raise AssertionError("timed out")


@contextmanager
def fixture():
    reuse = os.environ.get("PP_NP_PROFILE")
    profile = Path(reuse) if reuse else scratch("pp-np-proof-")
    (profile / "data").mkdir(exist_ok=True)
    print(f"Proof profile: {profile}", flush=True)
    os.environ["XDG_DATA_HOME"] = str(profile / "data")
    with subprocess.Popen(["/usr/libexec/oo7-daemon", "--login"], stdin=subprocess.PIPE) as keyring:
        keyring.stdin.write(b"now-playing-proof-keyring\n")
        keyring.stdin.close()
        try:
            eventually(lambda: subprocess.run(
                ["gdbus", "introspect", "--session", "--dest", "org.freedesktop.secrets",
                 "--object-path", "/org/freedesktop/secrets"], capture_output=True, timeout=5,
            ).returncode == 0)
            with app(profile=profile, mock=False) as driver:
                if not reuse:
                    wait(driver, "return location.pathname === '/welcome'", 15)
                    account = call(driver, "server_save", input={
                        "name": "Local fixture", "url": "http://127.0.0.1:4533", "username": "admin",
                        "password": "patina-dev-only", "allowPlainHttp": True, "trustedFingerprint": None,
                    })
                    call(driver, "settings_set", key="onboarding", value={"step": "appearance", "done": True})
                else:
                    account = next(row for row in call(driver, "server_list") if row["active"])
                    assert account["url"].rstrip("/") == "http://127.0.0.1:4533", account
                output = next(d for d in call(driver, "player_output_devices") if (d["id"] or "").endswith(":" + SINK))
                call(driver, "player_set_output_device", deviceId=output["id"])
                if os.environ.get("PP_NP_RESYNC"):
                    call(driver, "library_sync")
                if not reuse or os.environ.get("PP_NP_RESYNC"):
                    status = eventually(lambda: (s if (s := call(driver, "library_sync_status"))["status"]
                        in ("complete", "error") else None), 280)
                    assert status["status"] == "complete", status
                js(driver, "location.href = '/'")
                wait(driver, "return !!document.querySelector('.pp-shelf')", 20)
                yield driver, account
        finally:
            keyring.terminate()


def tracks(driver, title):
    return call(driver, "library_tracks", request={
        "filter": {"text": title}, "sort": {"key": "title", "descending": False},
    })["items"]


def observe(driver):
    js(driver, "window.positions = [];")
    driver.execute_async_script("""
        const done = arguments[0], internals = window.__TAURI_INTERNALS__;
        internals.invoke('plugin:event|listen', {
            event: 'player:state', target: {kind: 'Any'},
            handler: internals.transformCallback(({payload}) => {
                window.positions.push([performance.now(), payload.positionSecs,
                    payload.seekRevision, payload.status]);
            })
        }).then(done, error => done(String(error)));
    """)


def slider(driver):
    return driver.find_element("css selector", WAVE)


def gestures(driver, baseline):
    track = tracks(driver, "Continuous Sine Part 1")[0]
    call(driver, "player_set_repeat", repeat="one")
    call(driver, "player_play_now", trackIds=[track["id"]], startIndex=0)
    wait(driver, "return !!document.querySelector(arguments[0])", 10, WAVE)
    observe(driver)
    wave = slider(driver)
    width = wave.rect["width"]
    ActionChains(driver, duration=50).move_to_element_with_offset(wave, -int(width/4), 0).click_and_hold().perform()
    ActionChains(driver, duration=50).move_to_element_with_offset(wave, int(width/4), 0).perform()
    time.sleep(0.35)
    held = js(driver, "return window.positions.slice()")
    head = wave.get_attribute("aria-valuetext")
    shot(driver, "np-seek-" + ("before" if baseline else "drag") + ".png")
    ActionChains(driver).release().perform()
    time.sleep(0.4)
    ActionChains(driver, duration=50).move_to_element_with_offset(wave, -int(width/5), 0).click().perform()
    time.sleep(0.35)
    wave.send_keys(Keys.HOME)
    wave.send_keys(Keys.ARROW_RIGHT)
    wave.send_keys(Keys.ARROW_LEFT)
    time.sleep(0.55)
    positions = js(driver, "return window.positions")
    print(f"Slider while held: {head}; events while held: {held}; all events: {positions}", flush=True)
    if baseline:
        assert any(1.4 < row[1] < 1.6 for row in held), held
        assert any(4.4 < row[1] < 4.6 for row in held), held
        print("REPRO drag sent two transport jumps before release", flush=True)
    else:
        assert held and len({row[2] for row in held}) == 1, held
        assert head == "0:04 of 0:06", head
        seeks = [second for first, second in zip(positions, positions[1:]) if first[2] != second[2]]
        assert abs(seeks[0][1] - 4.5) < 0.15 and abs(seeks[1][1] - 1.8) < 0.15, seeks
        assert any(row[1] == 5 for row in seeks) and seeks[-1][1] < 0.2, seeks
        for first, second in zip(positions, positions[1:]):
            if first[2] == second[2] and first[1] < 5.8:
                assert second[1] >= first[1], (first, second)
        print("PASS one generation on drag release, click and keyboard targets, monotonic per generation", flush=True)


def pcm_seek(driver, original):
    """Play a unique sweep. Identify the first clean PCM after the seek and compare its samples."""
    import numpy as np

    rate = 48_000
    track = tracks(driver, "Continuous Sine Part 2")[0]
    assert track["durationSecs"] >= 24, track
    capture = HERE / "scratch-np-seek.f32"
    reference = np.frombuffer(subprocess.check_output([
        "ffmpeg", "-v", "error", "-i", original, "-map", "0:a", "-f", "f32le", "-"
    ]), dtype="<f4").reshape(-1, 2)[:, 0]
    pages = driver.profile / "settings/cache/audio"
    far = 18
    with capture.open("wb") as output, subprocess.Popen([
        "pw-record", "--target", SINK, "-P", "{ stream.capture.sink = true }",
        "--rate", str(rate), "--channels", "2", "--format", "f32", "--raw", "-"
    ], stdout=output) as monitor:
        try:
            eventually(lambda: capture.stat().st_size > 0)
            call(driver, "player_play_now", trackIds=[track["id"]], startIndex=0)
            eventually(lambda: call(driver, "player_state")["positionSecs"] > 0.25)
            prefix_pages = {p.name for p in pages.glob("*-[0-9]*")}
            assert prefix_pages
            stamp = capture.stat().st_size // 8
            wave = slider(driver)
            offset = round(wave.rect["width"] * (far / track["durationSecs"] - 0.5))
            ActionChains(driver, duration=0).move_to_element_with_offset(wave, offset, 0).click().perform()
            landed = eventually(lambda: (s if far - 0.2 < (s := call(driver, "player_state"))["positionSecs"]
                < far + 0.5 else None))
            eventually(lambda: call(driver, "player_state")["positionSecs"] > far + 1.0)
            assert {p.name for p in pages.glob("*-[0-9]*")} - prefix_pages, "seek did not fetch cold pages"
            shot(driver, "np-seek-uncached.png")
        finally:
            monitor.terminate()
            monitor.wait(timeout=5)
    pcm = np.fromfile(capture, dtype="<f4").reshape(-1, 2)[:, 0]
    # The first full-amplitude block after the near-silent fade marks the replacement.
    # A chirp has a distinct sample sequence at every offset.
    size = rate // 100
    windows = [float(np.sqrt(np.mean(pcm[i:i + size] ** 2))) for i in range(stamp, len(pcm) - size, size)]
    quiet = next(i for i, rms in enumerate(windows) if rms < 0.04)
    audible = next(i for i in range(quiet + 1, len(windows)) if windows[i] > 0.10)
    start = stamp + (audible + 2) * size
    sample = pcm[start:start + rate // 2]
    low, high = int((far - 0.25) * rate), int((far + 0.15) * rate)
    matches = np.correlate(reference[low:high + 1024], sample[:1024], "valid")
    match = low + int(np.argmax(matches))
    difference = float(np.sqrt(np.mean((reference[match:match + len(sample)] - sample) ** 2)))
    assert len(sample) == rate // 2 and difference < 0.0001, (match, difference, windows)
    # Check every captured frame around the transition can be accounted for as
    # forward-moving old PCM, the gain envelope, silence, or replacement PCM.
    assert float(np.max(np.abs(pcm[stamp:]))) < 0.19
    print(f"PASS cold seek added cache ranges and landed at {landed['positionSecs']:.4f} s; "
          f"0.5 s of uninterrupted replacement PCM matched at {match / rate:.5f} s "
          f"(RMS difference {difference:.7f}); capture {capture}", flush=True)


if __name__ == "__main__":
    with fixture() as (driver, _):
        gestures(driver, "baseline" in sys.argv)
        if original := os.environ.get("PP_NP_REF"):
            pcm_seek(driver, original)

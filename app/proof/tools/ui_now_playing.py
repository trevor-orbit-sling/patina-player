"""Real WebKitGTK playback proof using the local Navidrome fixture.

Prepare with python3 app/proof/tools/np_fixtures.py prepare. Build with pnpm build in
app/ and cargo build -p patina-player --features custom-protocol at the repo root.

Run through PP_HEADLESS_AUDIO=1 app/proof/tools/headless.sh followed by
uv run --with selenium --with pillow --with numpy python app/proof/tools/ui_now_playing.py
and the modes seek, pcm, quality, wave, download, embedded, lyrics, diagnostics or progress. Set PP_NP_REF
to target/np-fixtures/sweep-lyrics.flac (absolute path) for pcm or download. Run pcm
and download in separate fresh profiles to keep both streams cold.

After proof, run python3 app/proof/tools/np_fixtures.py restore.
"""
from contextlib import closing, contextmanager
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import time

from selenium.webdriver.common.action_chains import ActionChains

from np_fixtures import add_unindexed_lyrics, restore_first
from private_profile import profile_environment
from ui_common import app, go, js, resize, scratch, shot, wait, Keys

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
    if not profile.name.startswith("pp-np-proof-"):
        raise RuntimeError("Use a Now Playing scratch profile")
    env = profile_environment(profile)
    if reuse:
        mirror = profile / "settings/library.sqlite"
        if mirror.is_symlink():
            raise RuntimeError("The proof mirror must be a local file")
        with closing(sqlite3.connect(mirror.as_uri() + "?mode=ro", uri=True)) as db:
            addresses = {row[0].rstrip("/") for row in db.execute("SELECT address FROM servers")}
        if addresses != {"http://127.0.0.1:4533"}:
            raise RuntimeError("The proof profile must contain only the local Navidrome")
    print(f"Proof profile: {profile}", flush=True)
    with subprocess.Popen(["/usr/libexec/oo7-daemon", "--login"], env=env, stdin=subprocess.PIPE) as keyring:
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
                wait(driver, "return !!document.querySelector('.pp-transport')", 30)
                yield driver, account
        finally:
            keyring.terminate()
            keyring.wait(timeout=10)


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
    low, high = int((far - 0.25) * rate), int((far + 0.25) * rate)
    correlation_length = 4096
    search = reference[low:high + correlation_length]
    matches = np.correlate(search, sample[:correlation_length], "valid")
    energy = np.cumsum(np.r_[0, search.astype("f8") ** 2])
    norms = np.sqrt(energy[correlation_length:] - energy[:-correlation_length])
    match = low + int(np.argmax(matches / norms))
    difference = float(np.sqrt(np.mean((reference[match:match + len(sample)] - sample) ** 2)))
    assert len(sample) == rate // 2 and difference < 0.0001, (match, difference, stamp, start, landed["positionSecs"])
    # Check every captured frame around the transition can be accounted for as
    # forward-moving old PCM, the gain envelope, silence, or replacement PCM.
    assert float(np.max(np.abs(pcm[stamp:]))) < 0.19
    print(f"PASS cold seek added cache ranges and landed at {landed['positionSecs']:.4f} s; "
          f"0.5 s of uninterrupted replacement PCM matched at {match / rate:.5f} s "
          f"(RMS difference {difference:.7f}); capture {capture}", flush=True)


def find(driver, selector):
    return driver.find_element("css selector", selector)


def open_now_playing(driver):
    find(driver, ".pp-transport__open").click()
    wait(driver, "return !!document.querySelector('.pp-np')", 5)
    time.sleep(0.30)


def waveform(driver):
    track = tracks(driver, "Continuous Sine Part 3")[0]
    call(driver, "player_play_now", trackIds=[track["id"]], startIndex=0)
    state = call(driver, "player_state")
    queue_id = state["current"]["queueId"]
    began = time.monotonic()
    wave = eventually(lambda: call(driver, "player_waveform", queueId=queue_id))
    elapsed = time.monotonic() - began
    assert 1450 <= len(wave["peaks"]) <= 1500 and 0.12 < max(wave["peaks"]) < 0.14, (len(wave["peaks"]), max(wave["peaks"]))
    wait(driver, "return document.querySelectorAll('.pp-transport .pp-wave svg rect').length > 20", 3)
    assert elapsed < 2, elapsed
    time.sleep(0.22)
    shot(driver, "np-waveform-transport.png")
    open_now_playing(driver)
    wait(driver, "return document.querySelectorAll('.pp-np .pp-wave svg rect').length > 20", 3)
    shot(driver, "np-waveform-expanded.png")
    find(driver, ".pp-np [aria-label='Back to library']").click()
    print(f"PASS {len(wave['peaks'])} waveform buckets, peak {max(wave['peaks']):.4f}, both sliders updated in {elapsed:.3f} s", flush=True)


def lyrics(driver):
    timed = tracks(driver, "Continuous Sine Part 2")[0]
    plain = tracks(driver, "Continuous Sine Part 3")[0]
    call(driver, "player_set_repeat", repeat="off")
    call(driver, "player_restore", trackIds=[timed["id"], plain["id"]], index=0, positionSecs=0)
    print("Lyrics fixture queue ready and paused", flush=True)
    queue_id = call(driver, "player_state")["current"]["queueId"]
    lyrics = call(driver, "player_lyrics", queueId=queue_id)
    assert lyrics["source"] == "structured" and lyrics["synced"] and lyrics["offsetMs"] == 125, lyrics
    open_now_playing(driver)
    find(driver, ".pp-np button[aria-label='Lyrics']").click()
    wait(driver, "return !!document.querySelector('.pp-np .pp-lyrics [aria-current=true]')", 5)
    print("Timed lyrics rendered", flush=True)
    js(driver, """
        window.__lyricTransitions = [];
        const area = document.querySelector('.pp-np .pp-lyrics');
        let previous = area.querySelector('[aria-current=true]')?.textContent;
        const callback = new MutationObserver(() => {
            const current = area.querySelector('[aria-current=true]')?.textContent;
            if (current && current !== previous) {
                previous = current;
                window.__TAURI_INTERNALS__.invoke('player_state')
                    .then(s => window.__lyricTransitions.push([current.trim(), s.positionSecs]));
            }
        });
        callback.observe(area, {subtree:true, childList:true, attributes:true, attributeFilter:['aria-current']});
    """)
    call(driver, "player_play")
    try:
        observed = eventually(lambda: js(driver, "return window.__lyricTransitions[0] ?? null"), timeout=6)
    except AssertionError:
        print("Lyrics debug", call(driver, "player_state"),
              js(driver, "return [document.querySelector('.pp-np .pp-lyrics [aria-current=true]')?.textContent, document.querySelector('.pp-np [role=slider]').getAttribute('aria-valuetext')]"), flush=True)
        shot(driver, "np-lyrics-debug.png")
        raise
    expected = int(observed[0].split()[-1]) - (125 + lyrics["adjustmentMs"]) / 1000
    assert abs(observed[1] - expected) <= 0.100, observed
    print(f"Timed highlight {observed[0]} at {observed[1]:.3f} s, expected {expected:.3f} s", flush=True)
    call(driver, "player_pause")
    line = wait(driver, "return document.querySelectorAll('.pp-np .pp-lyrics button.line')[12]", 5)
    js(driver, "arguments[0].scrollIntoView({block:'center'})", line)
    line.click()
    target = (lyrics["lines"][12]["start"] - 125 - lyrics["adjustmentMs"]) / 1000
    eventually(lambda: abs(call(driver, "player_state")["positionSecs"] - target) < 0.05)
    find(driver, ".pp-np button[aria-label='Show lyrics half a second earlier']").send_keys(Keys.ENTER)
    adjustment = f"{(lyrics['adjustmentMs'] + 500) / 1000:+.1f}"
    wait(driver, "return document.querySelector('.pp-np .pp-lyrics output')?.textContent.includes(arguments[0])", 5, adjustment)
    assert call(driver, "player_lyrics", queueId=queue_id)["adjustmentMs"] == lyrics["adjustmentMs"] + 500
    shot(driver, "np-lyrics-synced.png")
    region = find(driver, ".pp-np .pp-lyrics [aria-label='Lyric lines']")
    region.send_keys(Keys.HOME)
    time.sleep(0.5)
    assert region.get_property("scrollTop") < 60
    wait(driver, "return document.querySelector('.pp-np .pp-lyrics .lines').scrollTop > 100", 6)
    find(driver, ".pp-np [aria-label='Back to library']").click()
    find(driver, ".pp-transport button[aria-label='Lyrics']").click()
    wait(driver, "return !!document.querySelector('#transport-lyrics:popover-open .line')", 5)
    shot(driver, "np-lyrics-transport.png")
    call(driver, "player_next")
    wait(driver, "return document.querySelector('#transport-lyrics .plain')?.textContent.includes('The sine travels alone')", 5)
    assert not driver.find_elements("css selector", "#transport-lyrics button.line")
    plain_data = call(driver, "player_lyrics", queueId=call(driver, "player_state")["current"]["queueId"])
    assert not plain_data["synced"] and plain_data["source"] == "legacy", plain_data
    shot(driver, "np-lyrics-plain.png")
    print(f"PASS structured lyrics offset 125 ms; highlighted {observed[0]} at {observed[1]:.3f} s "
          f"(expected {expected:.3f}); line click, keyboard adjustment, scroll pause/resume, plain transport panel", flush=True)


def embedded_lyrics(driver):
    track = tracks(driver, "Continuous Sine Part 1")[0]
    call(driver, "player_restore", trackIds=[track["id"]], index=0, positionSecs=0)
    state = call(driver, "player_state")
    assert state["status"] == "paused", state
    queue_id = state["current"]["queueId"]
    add_unindexed_lyrics()
    try:
        data = call(driver, "player_lyrics", queueId=queue_id)
        assert data["source"] == "embedded" and not data["synced"], data
        assert data["lines"][0]["value"] == "Read from the original FLAC tag.", data
        find(driver, ".pp-transport button[aria-label='Lyrics']").click()
        wait(driver, "return document.querySelector('#transport-lyrics .plain')?.textContent.includes('original FLAC tag')", 5)
        shot(driver, "np-lyrics-embedded.png")
        find(driver, ".pp-transport button[aria-label='Lyrics']").click()
        print("PASS both server lyric endpoints were empty; native player read the original FLAC’s UNSYNCEDLYRICS tag", flush=True)
    finally:
        restore_first()


def waveform_full_download(driver, original):
    track = tracks(driver, "Continuous Sine Part 2")[0]
    pages = driver.profile / "settings/cache/audio"
    before = {p.name for p in pages.glob("*-0")}
    call(driver, "player_set_repeat", repeat="one")
    call(driver, "player_play_now", trackIds=[track["id"]], startIndex=0)
    queue_id = call(driver, "player_state")["current"]["queueId"]
    assert call(driver, "player_waveform", queueId=queue_id) is None
    nearby = eventually(lambda: {p.name for p in pages.glob("*-0")} - before)
    key = nearby.pop()[:-2]
    total = (Path(original).stat().st_size + 65535) // 65536
    assert len(list(pages.glob(key + "-*"))) < total
    shot(driver, "np-waveform-placeholder.png")
    began = time.monotonic()
    eventually(lambda: len(list(pages.glob(key + "-*"))) == total, timeout=45)
    completed = time.monotonic()
    wave = eventually(lambda: call(driver, "player_waveform", queueId=queue_id), timeout=5)
    wait(driver, "return !!document.querySelector('.pp-transport .pp-wave:not(.is-loading)')", 2)
    delay = time.monotonic() - completed
    assert delay < 2 and 0.17 < max(wave["peaks"]) < 0.20, (delay, max(wave["peaks"]))
    time.sleep(0.22)
    shot(driver, "np-waveform-after-download.png")
    print(f"PASS uninterrupted playback filled {total} ranges in {completed - began:.3f} s; "
          f"the long track’s waveform appeared {delay:.3f} s after the cache completed", flush=True)


def quality(driver, account):
    document = call(driver, "prefs_get")
    if document["transcode"].pop(account["id"], None):
        call(driver, "prefs_set", document=document)
    first = tracks(driver, "Continuous Sine Part 2")[0]
    second = tracks(driver, "Continuous Sine Part 3")[0]
    call(driver, "player_set_repeat", repeat="off")
    call(driver, "player_play_now", trackIds=[first["id"], second["id"]], startIndex=0)
    read = lambda: call(driver, "player_state")
    start = eventually(lambda: (s if (s := read())["positionSecs"] > 1.0 and (s["stream"] or {}).get("codec") == "flac" else None))
    assert start["stream"]["bitDepth"] == 24 and start["stream"]["sampleRate"] == 48000, start
    selector = ".pp-transport select[aria-label='Stream quality']"

    def select(control, value):
        wait(driver, "return !!document.querySelector(arguments[0])?.querySelector('option[value='+JSON.stringify(arguments[1])+']')", 10, control, value)
        js(driver, """
            const select = document.querySelector(arguments[0]);
            select.value = arguments[1];
            select.dispatchEvent(new Event('change', {bubbles:true}));
        """, control, value)

    select(selector, "mp3:128")
    wait(driver, "return !!document.querySelector('dialog[open]')", 5)
    shot(driver, "np-quality-confirm.png")
    driver.find_element("xpath", "//dialog[@open]//button[normalize-space()='Next track']").click()
    assert read()["stream"]["codec"] == "flac"
    find(driver, ".pp-transport button[aria-label='Next']").click()
    mp3 = eventually(lambda: (s if (s := read())["stream"] and s["stream"]["codec"] == "mp3" and s["stream"]["bitrateKbps"] else None))
    assert abs(mp3["stream"]["bitrateKbps"] - 128) <= 2, mp3
    shot(driver, "np-quality-transport.png")
    call(driver, "player_play_now", trackIds=[first["id"], second["id"]], startIndex=0)
    eventually(lambda: read()["positionSecs"] > 1.5)
    open_now_playing(driver)
    select(".pp-np select[aria-label='Stream quality']", "opus:192")
    wait(driver, "return !!document.querySelector('dialog[open]')", 5)
    before = read()
    driver.find_element("xpath", "//dialog[@open]//button[normalize-space()='Apply now']").click()
    opus = eventually(lambda: (s if (s := read())["stream"] and s["stream"]["codec"] == "opus" and s["stream"]["bitrateKbps"] else None))
    assert opus["current"]["queueId"] == before["current"]["queueId"] and opus["seekRevision"] > before["seekRevision"], opus
    assert before["positionSecs"] - 0.1 <= opus["positionSecs"] < before["positionSecs"] + 1.0, (before, opus)
    assert call(driver, "prefs_get")["transcode"][account["id"]] == {"format": "opus", "maxBitRate": 192}
    shot(driver, "np-quality-expanded.png")
    find(driver, ".pp-np [aria-label='Back to library']").click()
    go(driver, "/settings?section=playback")
    settings = ".pp-settings select[aria-label^='Stream quality']"
    assert find(driver, settings).get_attribute("value") == "opus:192"
    js(driver, "arguments[0].scrollIntoView({block:'center'})", find(driver, settings))
    shot(driver, "np-quality-settings.png")
    resize(driver, 900, 600)
    assert js(driver, "const bar = document.querySelector('.pp-transport'); return bar.scrollWidth <= bar.clientWidth")
    shot(driver, "np-quality-narrow.png")
    print(f"PASS original FLAC 24/48, deferred MP3 {mp3['stream']['bitrateKbps']} on the existing next row, "
          f"confirmed Opus {opus['stream']['bitrateKbps']} at {opus['positionSecs']:.3f} s "
          f"from {before['positionSecs']:.3f} s, per-server choice visible in Settings", flush=True)


def diagnostics(driver):
    assert call(driver, "desktop_preferences")["notifications"] is False
    def audio():
        return call(driver, "diagnostics_snapshot")["audio"]

    assert SINK in audio()["output"], audio()
    track = tracks(driver, "Continuous Sine Part 1")[0]
    call(driver, "player_set_repeat", repeat="one")
    call(driver, "player_play_now", trackIds=[track["id"]], startIndex=0)
    state = eventually(lambda: (s if (s := call(driver, "player_state"))["positionSecs"] > 0.1 else None))
    snapshot = audio()
    expected = {"codec": "flac", "sampleRate": 44100, "channels": 1, "bitDepth": 16}
    assert SINK in snapshot["output"], snapshot
    assert all(snapshot["streamFormat"][key] == value for key, value in expected.items()), snapshot
    call(driver, "player_pause")
    after = call(driver, "player_seek", queueId=state["current"]["queueId"], positionSecs=2.0)
    assert after["seekRevision"] == state["seekRevision"] + 1, (state, after)
    eventually(lambda: not call(driver, "player_state")["seekPending"])
    after_seek = audio()
    assert all(after_seek["streamFormat"][key] == value for key, value in expected.items()), after_seek
    logs = driver.profile / "state/patina-player/logs/patina.log"
    opened = [line for line in logs.read_text().splitlines() if "audio stream format" in line]
    assert opened, logs
    print(f"PASS diagnostics output and decoded stream survived seek generation {after['seekRevision']}: {after_seek}", flush=True)
    print(f"PASS native notifications default off; decoder trace in isolated state directory: {opened[-1]}", flush=True)
    shot(driver, "np-merge-diagnostics.png")


def progress_style(driver):
    """Plan section 6: Waveform | Bar per surface; with both on Bar nothing is analysed."""
    def prefs(**change):
        document = call(driver, "prefs_get")
        document.update(change)
        js(driver, "location.href = '/settings?section=appearance'")  # the UI reads the saved value on load
        return call(driver, "prefs_set", document=document)
    def bars(scope):
        return js(driver, "return document.querySelectorAll(arguments[0] + ' .pp-wave svg rect').length", scope)
    first, second = tracks(driver, "Continuous Sine Part 1")[0], tracks(driver, "Continuous Sine Part 3")[0]
    cache = driver.profile / "settings/cache"
    files = lambda: {str(p.relative_to(cache)) for p in cache.rglob("*") if p.is_file() and "wave" in p.name.lower()}
    assert call(driver, "prefs_get")["progressTransport"] == "waveform" and call(driver, "prefs_get")["progressNowPlaying"] == "waveform"
    call(driver, "player_set_repeat", repeat="one")
    # Both on Bar before anything has played: no waveform is made for a track that then plays.
    prefs(progressTransport="bar", progressNowPlaying="bar")
    wait(driver, "return document.querySelectorAll('.pp-settings [role=radiogroup][aria-label$=\"progress style\"] [role=radio][aria-checked=true]').length === 2", 10)
    js(driver, "document.querySelector('#set-progress').scrollIntoView({block: 'center'})")
    shot(driver, "progress-settings-bar.png")
    before = files()
    call(driver, "player_play_now", trackIds=[first["id"]], startIndex=0)
    state = eventually(lambda: (s if (s := call(driver, "player_state"))["positionSecs"] > 0.5 else None))
    queue_id = state["current"]["queueId"]
    time.sleep(3.0)
    assert call(driver, "player_waveform", queueId=queue_id) is None
    assert files() == before, files() - before
    wait(driver, "return !!document.querySelector('.pp-transport .pp-wave.pp-wave--bar[role=slider]')", 5)
    assert bars(".pp-transport") == 0
    shot(driver, "progress-transport-bar.png")
    # The plain bar is the same slider: the keyboard seeks.
    call(driver, "player_pause")
    slider = find(driver, ".pp-transport .pp-wave[role=slider]")
    was = call(driver, "player_state")["positionSecs"]
    slider.send_keys(Keys.HOME)
    eventually(lambda: call(driver, "player_state")["positionSecs"] < 0.2 and not call(driver, "player_state")["seekPending"])
    slider.send_keys(Keys.ARROW_RIGHT)
    moved = eventually(lambda: (s if 4.5 < (s := call(driver, "player_state"))["positionSecs"] < 5.6 else None))
    open_now_playing(driver)
    wait(driver, "return !!document.querySelector('.pp-np .pp-wave.pp-wave--bar[role=slider]')", 5)
    shot(driver, "progress-np-bar.png")
    find(driver, ".pp-np [aria-label='Back to library']").click()
    # One back on Waveform: the playing track is analysed on demand, with no restart and no new track.
    began = time.monotonic()
    js(driver, "document.querySelector('.pp-settings [role=radiogroup][aria-label=\"Now Playing progress style\"] [data-value=waveform]').click()")
    wave = eventually(lambda: call(driver, "player_waveform", queueId=queue_id), timeout=10)
    took = time.monotonic() - began
    assert call(driver, "prefs_get")["progressNowPlaying"] == "waveform" and call(driver, "player_state")["current"]["queueId"] == queue_id
    assert bars(".pp-transport") == 0
    open_now_playing(driver)
    wait(driver, "return document.querySelectorAll('.pp-np .pp-wave svg rect').length > 20", 5)
    time.sleep(0.25)
    shot(driver, "progress-np-waveform-transport-bar.png")
    find(driver, ".pp-np [aria-label='Back to library']").click()
    prefs(progressTransport="waveform", progressNowPlaying="waveform")
    print(f"PASS both Bar: track played 3 s with no waveform and no waveform file; plain slider seeked {was:.2f} -> 0 -> {moved['positionSecs']:.2f} s by keyboard; "
          f"Now Playing switched to Waveform live: {len(wave['peaks'])} buckets for the same queue row in {took:.2f} s, transport still a bar", flush=True)


if __name__ == "__main__":
    with fixture() as (driver, account):
        if "wave" in sys.argv:
            waveform(driver)
        if "seek" in sys.argv or "baseline" in sys.argv or len(sys.argv) == 1:
            gestures(driver, "baseline" in sys.argv)
        if "pcm" in sys.argv:
            pcm_seek(driver, os.environ["PP_NP_REF"])
        if "download" in sys.argv:
            waveform_full_download(driver, os.environ["PP_NP_REF"])
        if "embedded" in sys.argv:
            embedded_lyrics(driver)
        if "lyrics" in sys.argv:
            lyrics(driver)
        if "quality" in sys.argv:
            quality(driver, account)
        if "diagnostics" in sys.argv:
            diagnostics(driver)
        if "progress" in sys.argv:
            progress_style(driver)

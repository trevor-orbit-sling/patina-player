"""Settings > General and Settings > Playback on the REAL backend, against the local Navidrome
container only, in the private headless session (same private Secret Service as ui_onboarding.py).

Run:  PP_BINARY=target/release/patina-player app/proof/tools/headless.sh uv run --with selenium --with pillow python app/proof/tools/ui_settings.py
"""
import json, os, subprocess, sys, time
from ui_common import BINARY, Log, app, errors, go, js, scratch, shot, wait
from selenium.webdriver.common.by import By

assert os.environ["XDG_RUNTIME_DIR"].startswith("/tmp/pp-headless-")
PASSWORD = os.environ.get("PATINA_DEV_PASSWORD", "patina-dev-only")
log = Log("ui-settings.txt", f"Settings > General and Playback on the real backend, local Navidrome only: {BINARY}")
profile = scratch("pp-ui-settings-")
(profile / "data").mkdir()
os.environ["XDG_DATA_HOME"] = str(profile / "data")
keyring = subprocess.Popen(["/usr/libexec/oo7-daemon", "--login"], stdin=subprocess.PIPE, stdout=open(profile / "oo7.log", "w"), stderr=subprocess.STDOUT)
keyring.stdin.write(b"proof-only-keyring\n"); keyring.stdin.close(); time.sleep(1.5)
INVOKE = "return window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1] || {})"
call = lambda d, command, args=None: js(d, INVOKE, command, args)
settings = profile / "settings"
def switch(d, label_id): js(d, "document.querySelector(`[role=switch][aria-labelledby='${arguments[0]}']`).click()", label_id); time.sleep(0.5)
def on_disk(): return json.loads((settings / "prefs.json").read_text())

with app(profile=profile, mock=False) as d:
    wait(d, "return location.pathname === '/welcome'", 15)
    server = call(d, "server_save", {"input": {"name": "Fixture", "url": "http://127.0.0.1:4533", "username": "admin", "password": PASSWORD, "allowPlainHttp": True, "trustedFingerprint": None}})
    call(d, "settings_set", {"key": "onboarding", "value": {"step": "appearance", "done": True}})
    for _ in range(600):
        if call(d, "library_sync_status")["status"] in ("complete", "error"): break
        time.sleep(0.25)
    js(d, "location.href = '/'"); wait(d, "return !!document.querySelector('.pp-shelf')", 20); time.sleep(1.0)
    counts = call(d, "library_counts")
    log.note(counts["tracks"] > 0, f"signed in to the fixture through server_save and synced: {counts}")
    try:
        call(d, "player_output_devices"); call(d, "player_play_now", {"trackIds": [call(d, "library_tracks", {"request": {"limit": 1}})["items"][0]["id"]], "startIndex": 0})
        AUDIO = True; call(d, "player_clear_queue")
    except Exception as error:
        AUDIO = False
        log.note(None, f"NO AUDIO OUTPUT in the headless session ({str(error).splitlines()[0][:90]}). Everything below that needs sound to actually play is reported as NOT TESTED, not as passed.")

    log.section("Settings > General")
    go(d, "/settings?section=general", 0.8); shot(d, "settings-general.png")
    first = call(d, "prefs_get")
    log.note(first["restoreQueue"] is False and first["closeToBackground"] is False and first["audioCacheMb"] == 1024 and first["gainMode"] == "off" and first["transcode"] == {}, f"defaults from the backend: {first}")
    labels = js(d, "return [...document.querySelectorAll('#settings-panel .pp-set-row__label')].map((e) => e.textContent.trim())")
    log.note("Language" not in " ".join(labels), f"controls shown (no language row): {labels}")
    switch(d, "g-close-l"); switch(d, "g-restore-l")
    log.note(on_disk()["closeToBackground"] is True and on_disk()["restoreQueue"] is True, f"two switches flipped: prefs.json now has closeToBackground {on_disk()['closeToBackground']}, restoreQueue {on_disk()['restoreQueue']}")
    switch(d, "g-close-l")
    was = call(d, "desktop_preferences")["notifications"]; switch(d, "g-notify-l"); now = call(d, "desktop_preferences")["notifications"]; switch(d, "g-notify-l")
    log.note(was is True and now is False and call(d, "desktop_preferences")["notifications"] is True, f"track-change notifications: {was} -> {now} -> back on (desktop.json)")
    js(d, "const s = document.getElementById('g-limit'); s.value = '2048'; s.dispatchEvent(new Event('change', { bubbles: true }))"); time.sleep(0.6)
    log.note(on_disk()["audioCacheMb"] == 2048 and call(d, "cache_usage")["audioLimitBytes"] == 2048 * 1024 * 1024, f"cache limit to 2 GB: stored {on_disk()['audioCacheMb']} MB, the cache reports a limit of {call(d, 'cache_usage')['audioLimitBytes']:,} bytes")

    covers = settings / "cache" / "covers"
    go(d, "/albums", 2.5)   # loads real covers into the cache
    track = call(d, "library_tracks", {"request": {"limit": 3, "sort": {"key": "title", "descending": False}}})["items"]
    covers.mkdir(parents=True, exist_ok=True)
    real = len([p for p in covers.iterdir()])
    # The fixture library has no cover art, so nothing was fetched. Stand in two files named the way the cache names its own (64 hex digits).
    for n in ("ab" * 32, "0f" * 32): (covers / n).write_bytes(b"\x89PNG\r\n\x1a\n" + b"x" * 2000)
    used = call(d, "cache_usage")
    (covers / "keep-me.txt").write_text("not a cached cover")
    (covers / "someone-elses-folder").mkdir(exist_ok=True); (covers / "someone-elses-folder" / "inner.txt").write_text("leave me")
    log.note(used["coverFiles"] == real + 2 and used["coverBytes"] >= 4016, f"cover cache as the backend counts it ({real} fetched from the fixture, 2 stand-ins): {used}")
    go(d, "/settings?section=general", 0.8)
    shown = js(d, "return [...document.querySelectorAll('#settings-panel [role=status]')].map((e) => e.textContent.replace(/\\s+/g, ' ').trim())[0]")
    js(d, "[...document.querySelectorAll('#settings-panel button')].find((b) => b.textContent.trim().startsWith('Clear cache')).click()"); time.sleep(0.3)
    asked = js(d, "return document.querySelector('#settings-panel .pp-set-group__msg[role=status]')?.textContent.trim()"); shot(d, "settings-general-clear.png")
    js(d, "document.querySelector('#settings-panel .pp-btn--danger').click()"); time.sleep(1.5)
    after = call(d, "cache_usage")
    left = sorted(p.name for p in covers.iterdir())
    log.note(after["coverFiles"] == 0 and after["coverBytes"] == 0 and left == ["keep-me.txt", "someone-elses-folder"] and (covers / "someone-elses-folder" / "inner.txt").exists(),
             f"“{shown}”; Clear cache asks first (“{asked}”), then: {after}. Left in the cover folder, untouched: {left} (a stray file and a folder planted by this script: the clear only removes files the cache itself named)")
    library = call(d, "library_counts")
    log.note(library["tracks"] > 0 and (settings / "library.sqlite").exists(), f"the library and settings are still there: {library['tracks']:,} tracks")

    log.section("Settings > Playback")
    go(d, "/settings?section=playback", 0.8); shot(d, "settings-playback.png")
    devices = js(d, "return [...document.querySelectorAll('#p-device option')].map((o) => o.textContent)")
    log.note(len(devices) >= 1 and devices[0], f"output devices listed by the backend: {devices}")
    d.find_element(By.XPATH, "//*[@role='radiogroup'][@aria-label='Match loudness']//button[normalize-space()='Per album']").click(); time.sleep(0.5)
    js(d, "const s = document.getElementById('p-preamp'); s.value = '3.5'; s.dispatchEvent(new Event('change', { bubbles: true })); const f = document.getElementById('p-fallback'); f.value = '-6'; f.dispatchEvent(new Event('change', { bubbles: true }))"); time.sleep(0.6)
    g = on_disk()
    log.note((g["gainMode"], g["gainPreampDb"], g["gainFallbackDb"], g["gainPreventClipping"]) == ("album", 3.5, -6.0, True), f"ReplayGain: mode {g['gainMode']}, preamp {g['gainPreampDb']} dB, untagged {g['gainFallbackDb']} dB, prevent clipping {g['gainPreventClipping']} (stored and sent to the player; what it sounds like cannot be checked in a headless session)")
    js(d, "const s = document.querySelector('[id^=t-f-]'); s.value = 'opus'; s.dispatchEvent(new Event('change', { bubbles: true }))"); time.sleep(0.5)
    js(d, "const s = document.querySelector('[id^=t-r-]'); s.value = '128'; s.dispatchEvent(new Event('change', { bubbles: true }))"); time.sleep(0.5)
    t = on_disk()["transcode"]
    log.note(t == {server["id"]: {"format": "opus", "maxBitRate": 128}}, f"transcoding for this server stored as {t}")
    log.note(None, "NOT TESTED: that a track then really plays through the Opus stream, and that ReplayGain changes the level. Both need an audio output.")
    js(d, "const s = document.querySelector('[id^=t-f-]'); s.value = ''; s.dispatchEvent(new Event('change', { bubbles: true }))"); time.sleep(0.5)
    log.note(on_disk()["transcode"] == {}, "back to “Original file”: the server's entry is removed")
    call(d, "settings_set", {"key": "session.queue", "value": {"ids": [x["id"] for x in track], "index": 1, "positionSecs": 42}})
    log.note(not errors(d), f"no uncaught errors: {errors(d)}")

log.section("Pick up where you stopped: close the app, start it again (a saved session of 3 tracks, row 2, 42 s)")
with app(profile=profile, mock=False) as d:
    wait(d, "return !!document.querySelector('.pp-transport')", 20); time.sleep(2.0)
    s_, q = call(d, "player_state"), call(d, "player_queue")
    if AUDIO:
        log.note(len(q) == 3 and s_["index"] == 1 and s_["status"] != "playing" and 40 <= s_["positionSecs"] <= 46, f"after a restart: {len(q)} tracks, row {s_['index']}, {s_['status']} at {s_['positionSecs']:.0f} s")
    else:
        log.note(None, f"NOT TESTED: the restore itself. With no audio output the player cannot open, so the queue stayed empty ({len(q)} tracks) and the app carried on without an error on screen: {errors(d)}")
    log.note(js(d, "return !!document.querySelector('.pp-transport') && !document.querySelector('[role=alert]')"), "a restore that cannot happen does not block start-up or show an error")
keyring.terminate()
log.note(None, "NOT COVERED HERE: “Keep playing when the window is closed” is stored (checked above) but its effect on a real window close is not driven by this script: closing the window ends the WebDriver session.")
log.note(None, f"profile left in place: {profile}")
sys.exit(log.done())

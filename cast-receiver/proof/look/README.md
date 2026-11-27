# Desktop and TV comparisons

Each PNG contains two full-resolution 1920 × 1080 captures. The native Slint window is on the left and the Chromium receiver mock is on the right. Both use the same sleeve. Each fixture supplies its own track metadata and playback position.

[Playing](playing.png) · [Synced lyrics](lyrics.png) · [Long title and artist](long.png) · [Pale artwork](pale.png) · [Dark artwork](dark.png) · [Idle](idle.png)

The native references came from the production Now Playing components in the prebuilt debug fixtures. The empty Settings fixture opened Now Playing with Ctrl+N for the idle capture. The TV uses the sender’s clock and queue. Its plain progress bar is the native fallback when waveform peaks are unavailable.

## Chromium results

At both 1080p and 720p, all eight states passed with a minimum 5.01:1 calculated text contrast and a 0 px crossfade anchor difference. There were zero console errors, uncaught exceptions or external requests. The local CAF double also exercised throwing getters during a LOAD, appearance overrides and reset on the following track. [Verification output](verify.txt)

The DevTools trace covers 40 consecutive animation-frame intervals during normal mock playback at 1080p. The canvas transform changed during the sample. Its compositor layer recorded **zero paints**. The page recorded **zero layouts and four paints**, with 38 intervals free of both layout and paint. The run used headless Chrome 157 with software rendering. Load averages were 2.20, 2.49 and 3.00. [Layer counts and transform values](ken-burns.json) · [DevTools trace](ken-burns.trace.json.gz)

## Repeat locally

From the repository root, run `python3 cast-receiver/proof/verify.py`. It uses a separate Chromium profile, refreshes the WebP state gallery and records a new trace. Unzip the trace to open it in the DevTools Performance panel.

To regenerate the comparison PNGs, supply the path to a directory containing the existing native `np_fixture` and `settings-states` executables as `NATIVE_EXAMPLES`. The native capture needs the repository’s Fedora headless proof dependencies. Pillow handles the lossless pairing.

```sh
PP_HEADLESS_SIZE=1920x1080 app/proof/tools/headless.sh \
  /usr/bin/python3 cast-receiver/proof/look/capture_native.py \
  "$NATIVE_EXAMPLES" target/tv-look-native
PATINA_DESKTOP_PROOF="$PWD/target/tv-look-native" python3 cast-receiver/proof/verify.py
```

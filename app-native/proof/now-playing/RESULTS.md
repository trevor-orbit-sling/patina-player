# Native Now Playing proof

The app ran with its own XDG profile, D-Bus session and PipeWire sink under
`app/proof/tools/headless.sh`, using only `http://127.0.0.1:4533`. The dev corpus has no
cover art, so the capture driver places the tracked mock `vespertine.png` in its isolated
profile's mirror/cache. It does not alter the server.

- `just quick pp-app`: 24 tests passed, one ignored, including the cover-blur test.
- `just quick patina-player-native`: clippy and four tests passed after the shared preference fix.
- `merged-1280.log` and `merged-1744.log`: screen, quality, artist and album info, split and
  immersive captures in light, dark and black at the requested sizes. The driver also walks
  the quality trigger and Escape focus return, L toggle, queue and mini player. The dark large
  screenshot has equal 134 px outer margins for the cover/info group.
- `matrix-1280.log`, `matrix-1744.log` and `matrix/`: fixture captures of loading, empty,
  error, unsynced and 400-line synced lyrics in each theme at both sizes. For the large
  fixture the private monitor is 1744×921 and the fixture window is maximized.
- `fixture.log` and `worst-case-lyrics.png`: 400 lines, CJK, emoji and a long title; pointer
  and keyboard seeking, and follow pause/resume after five seconds idle. This is an in-process
  fixture, not a server response.
- `quality-walk.log`: keyboard format selection skips unavailable options; next-song Opus saves;
  applying it to the paused current FLAC retained the selected 0:05 position.
- `reduced-motion.log`: the private GSettings keyfile disabled the spectrum and the control
  updated when animations were re-enabled.
- `performance.json`: spectrum on used 122.50% of one core at loads 6.98–7.27; off used
  58.67% at loads 7.07–7.17. PSS was 166,101 KiB on and 163,750 KiB off, sampled over
  12 seconds each. This is a debug build in private headless Mutter, from commit 9cf1935,
  before the preference, merge and stable-model follow-ups. It exceeds the N.3 spectrum
  CPU and memory targets; no current-build measurement was taken because load was above 8.
- `contrast.py`: worst case over black and white covers with the token surface veil and five
  default TonalSpot schemes. Minimums: light 4.85:1, dark 4.86:1, black 6.11:1 for the
  current and quiet lyric text roles. This is a calculated bound, not sampled screenshot pixels.

The current femtovg renderer clears and redraws the full surface, so region-only redraw is not
met. The accessibility tree exposes the position slider and it works with keyboard input, but
AT-SPI did not expose its value interface in the proof environment. Complete keyboard coverage is still outstanding. See
`PARITY.md` for the checklist.

Final check: the single `just check` passed its Rust and dependency-policy stages but stopped
at `pnpm check` because `app/node_modules` was absent. After `pnpm install --frozen-lockfile`,
`cd app && pnpm check && pnpm build` passed separately (Svelte: 0 errors, 0 warnings; static
build completed). The original `just check` invocation exited nonzero and was not rerun.

The multi-artist picker is now implemented; `credits.log` and `credits-focus.png` show the
keyboard selection and visible focus. See `RENDERING.md` for the software and separate-surface
investigation; region-only redraw is still not shipped.

After the merge of main, `just quick patina-player-native` passed clippy and all five
native tests. The software-renderer experiment was not shipped; the requested decision
was to keep femtovg. With a stable spectrum model, software rendering damaged only the
spectrum rectangle after initialization, but its capture lost rounded cover clipping.
Replacing the model each frame damaged the full window. Spectrum model updates now retain
their model identity; femtovg still redraws the full surface.

The post-merge quality and reduced-motion proofs passed again. `matrix-1744.log` captured
all 15 large fixture combinations; the previous fixture-size failure was corrected by
maximizing it on a private 1744×921 monitor.

The follow-up uses the shared `QualityPickerBody` and reads the shared Now Playing settings.
The native event projection now coalesces position-only updates and bounds running-bitrate
updates. `quality-shared.log` records the dev-server conversion walk. A release build has
been prepared for the load-qualified comparison; `release_preflight.py` verifies live
spectrum input using generated pink-noise audio placed solely in the isolated proof cache.
The fixture does not change the dev server. See `performance_fixture.py` for its construction.

Release-priority follow-up: the release binary built successfully, and the isolated
preflight received changing spectrum input. At Trevor's direction the queued CPU sampling
was stopped while system load remained high; no new CPU or PSS numbers were recorded.
The native spectrum now defaults to 30 Hz, with a 60 Hz proof override. The historical
sample above predates the position/state redraw changes and is not a measurement of them.
The remaining unchecked keyboard/state proofs are follow-ups for the polish work.

Final release-priority check: `just check` passed `cargo fmt --check` and workspace
clippy, then was terminated by signal 15 while compiling `cargo test --workspace`.
Workspace tests and the remaining check stages did not complete in this invocation.

# Native Now Playing proof

The app ran with its own XDG profile, D-Bus session and PipeWire sink under
`app/proof/tools/headless.sh`, using only `http://127.0.0.1:4533`. The dev corpus has no
cover art, so the capture driver places the tracked mock `vespertine.png` in its isolated
profile's mirror/cache. It does not alter the server.

- `just quick pp-app`: 24 tests passed, one ignored, including the cover-blur test.
- `just quick patina-player-native`: clippy and four tests passed after the shared preference fix.
- `sine-1280.log` and `sine-1744.log`: screen, quality, artist and album info, split and
  immersive captures in light, dark and black at the requested sizes. The driver also walks
  the quality trigger and Escape focus return, L toggle, queue and mini player. The dark large
  screenshot has equal 134 px outer margins for the cover/info group.
- `matrix-1280.log` and `matrix/`: fixture captures of loading, empty, error, unsynced and
  400-line synced lyrics in each theme at 1280×800. The 1744×921 fixture capture failed:
  its window reported 1280 px wide; large captures of the actual app succeeded.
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
  before the preference-only follow-up. It exceeds the N.3 spectrum CPU and memory targets.
- `contrast.py`: worst case over black and white covers with the token surface veil and five
  default TonalSpot schemes. Minimums: light 4.85:1, dark 4.86:1, black 6.11:1 for the
  current and quiet lyric text roles. This is a calculated bound, not sampled screenshot pixels.

The current femtovg renderer clears and redraws the full surface, so region-only redraw is not
met. The accessibility tree exposes the position slider and it works with keyboard input, but
AT-SPI did not expose its value interface in the proof environment. Multi-artist credit selection,
large worst-case state captures, and complete keyboard coverage are still outstanding. See
`PARITY.md` for the checklist.

Final check: the single `just check` passed its Rust and dependency-policy stages but stopped
at `pnpm check` because `app/node_modules` was absent. After `pnpm install --frozen-lockfile`,
`cd app && pnpm check && pnpm build` passed separately (Svelte: 0 errors, 0 warnings; static
build completed). The original `just check` invocation exited nonzero and was not rerun.

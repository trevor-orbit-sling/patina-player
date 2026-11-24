# Native UI bake-off: Slint vs iced vs Dioxus Native (Blitz), against the current Tauri/WebKit UI

Decision by Trevor (2026-11-24): "I'm down with going native." Goal: the lightest, most responsive
UI that can still look like `design/master.html`. Pick on measured numbers, not opinion.

## Why

The Tauri UI totals ~280 MiB PSS idle (WebKit ~200 MiB of it), is capped at 60 Hz by WebKitGTK's
page setting, and starts a browser engine. Target for the native UI: under 100 MiB total idle,
under 130 MiB playing, display-rate frames (Trevor's monitor is 3440x1440 @ 180 Hz), cold start to
first frame under 300 ms.

## What stays

All backend crates are UI-agnostic and stay: pp-subsonic, pp-library, pp-audio, pp-theme,
pp-styles, pp-desktop. The app glue in `app/src-tauri/src` (player, server, library, settings,
prefs, info, lyrics, covers) is mostly reusable once the `#[tauri::command]` layer is replaced.

## The spike (identical for every contender)

Each spike is a new binary crate `spikes/<toolkit>/` in the workspace (workspace member added in the
spike's own branch only), depending on pp-theme and pp-library. No Tauri.

Screens, matching `design/master.html` and `design/DESIGN.md` as closely as the toolkit allows:

1. **Window shell:** integrated header bar with drag region, window buttons per a layout string,
   sidebar with nav + counts, header with a Jump field, collapsible queue panel, transport bar.
2. **Albums grid:** 8,003 albums from a copy of the dev mirror (`library.sqlite` from a dev-server
   sync; path via env `PP_SPIKE_DB`), virtualised, cover thumbnails loaded asynchronously from the
   dev server through pp-subsonic (or from a local folder of test JPEGs if simpler), scaled to the
   tile size, cached. Smooth fling scroll.
3. **Tracks table:** 100,006 rows, virtualised, 5 columns, keyboard navigation.
4. **Now Playing:** balanced layout (plan 2026-11-24-quality-and-lyrics §5): big cover, title block,
   waveform slider (static waveform data), transport, a live 64-band spectrum animated from a
   synthetic frame source at display rate, and the Immersive lyrics view over a blurred, dimmed cover
   (if the toolkit can't blur, use a downscaled pre-blurred image computed in Rust with `image` and
   say so).
5. **Theming:** all colours from pp-theme Material 3 tokens; "Next" switches cover and re-themes
   the whole window with a 320 ms colour cross-fade; light / dark / black modes.
6. **Jump (Ctrl+K):** overlay with a text field querying pp-library search, grouped results,
   keyboard navigation, opens with no animation.
7. **Fonts:** system font default, plus Inter loaded from a bundled file; CJK title renders.

## Measurements (same harness for all, including the current Tauri app)

Run in an isolated headless Wayland session (`app/proof/tools/headless.sh` pattern: private XDG
dirs, no portal, findmnt checks; never Trevor's live desktop). Record `uptime` load with every
number; numbers only count at load < 8.

- PSS (smaps_rollup) of every process of the app: idle on the albums grid; after flinging the grid
  top to bottom; Now Playing with spectrum for 2 minutes; after 50 open/close cycles of Jump and
  Now Playing.
- CPU: idle (should be ~0), during spectrum, during fling.
- Cold start to first frame (process start to first presented frame).
- Frame pacing during fling and spectrum: present timestamps, % on time at the compositor's
  refresh (set the headless virtual monitor to 180 Hz if the compositor allows; else 60 and say so).
- Binary size (release, stripped) and build time from clean.
- Look: screenshots of every screen in dark and light; side by side with master.html renders.
- Accessibility: does the toolkit expose an accessibility tree (AccessKit or AT-SPI)? Check with
  `accerciser`-style query or the toolkit's own inspector; keyboard focus visible everywhere.
- Text: CJK, emoji, long titles with ellipsis, text selection in a field, IME note.
- Wayland: client-side decorations/drag/resize work, fractional scaling, correct app id.

## Rules for spike agents

- AGENTS.md applies (no unsafe in our code, light builds: your worktree has `.cargo/config.toml`
  with `jobs = 3`; one release build per spike at the end; no recursive deletes of anything you
  didn't create; never the live desktop or Trevor's real profile/server).
- Time box: aim for a working spike and full measurements in one long session; record what you
  couldn't do rather than over-polishing.
- Licences: record the toolkit's licence and confirm GPL-3.0-or-later compatibility.
- Report a filled-in scorecard (below) plus screenshot paths and honest notes on developer
  experience (how hard each screen was, what fought you).

## Scorecard

| | Tauri/WebKit (today) | Slint | iced | Dioxus Native |
|---|---|---|---|---|
| Idle PSS (MiB) | 391 stable / 464 peak; load 3.54 | | | |
| Fling PSS / CPU | 390 MiB stable / 0.98% mean; load 3.50 | | | |
| Now Playing + spectrum PSS / CPU | No eligible active-spectrum sample; paused pass 489 MiB / 0.36%, load 5.84 | | | |
| 50 cycles growth | No eligible stripped result; earlier unstripped pass −39 MiB (load 6.71 / 5.28), verified stripped pass load 17.23 | | | |
| Cold start to first frame | 3.29 s to WebDriver visible-state acknowledgement; load 3.27 | | | |
| Frames on time (fling / spectrum) | Fling rAF: 100% at 62.3 Hz, p95 17 ms; load 3.50. Present timestamps unavailable. | | | |
| Binary size | 25.2 MiB stripped (`strip --strip-all`); static file size, load N/A | | | |
| Build time (clean) | Not measured clean with embedded UI; incremental custom-protocol rebuild 2m44 (build load not sampled; excluded) | | | |
| Blur, cross-fade, spectrum fidelity | Playing spectrum and cover shown; blur / theme cross-fade not timed | | | |
| Look vs master.html (1-5) | 4/5, light screenshots reviewed; no paired master render | | | |
| Accessibility tree | Not inspected | | | |
| CJK / emoji / IME | CJK visible; emoji and IME not tested | | | |
| Wayland CSD / scaling | Mutter accepted a 1920x1200@180 monitor request; actual mode, CSD and fractional scaling not verified | | | |
| Dev effort per screen (notes) | Existing Svelte screens; proof adapter reused. Release required `custom-protocol` to embed UI. | | | |
| Licence | MIT/Apache | GPL-3 / royalty-free | MIT | MIT/Apache |

### Tauri measurement notes

- The valid idle and fling figures above are stable medians of the last five 1-second samples from
  the stripped release binary. The first eligible 50-cycle pass used an unstripped binary and did
  not assert each state; a later stripped pass verified Jump and Now Playing open and close, but its
  cycle samples exceeded the load limit.
- Active spectrum playback was confirmed visually and produced 49.6 received/drawn frames per
  second over 121.8 seconds, but that run's maximum system load was 17.36, so the rate and its PSS / CPU
  are excluded from the scorecard. The eligible paused reference is labeled separately above.
- The 3.29-second startup figure is the harness's first visible-state acknowledgement through
  WebDriver, not a compositor presentation timestamp. Mutter received the `@180` mode request;
  WebKit rAF measured about 62 Hz during fling. Exact compositor presents are unavailable here.
- Screenshots: `tools/bench/screenshots/tauri-albums.png` and
  `tools/bench/screenshots/tauri-now-playing.png` (light mode, 1920x1200). The Albums screen uses
  the mock 8,000-album / 100,000-track fixture. Dark screenshots and paired `master.html` renders
  were not captured.
- The initial release compile took 5m48 but had neither the built Svelte assets nor Tauri's
  `custom-protocol` feature, so it was not a valid baseline artifact. After `pnpm build`, the final
  feature-enabled rebuild linked with cached dependencies in 2m44; load was not sampled across that
  compile. These durations are retained as process notes, not eligible bake-off build-time scores.
  A clean build-time comparison remains outstanding.

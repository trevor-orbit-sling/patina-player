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
| Idle PSS (MiB) | | | | |
| Fling PSS / CPU | | | | |
| Now Playing + spectrum PSS / CPU | | | | |
| 50 cycles growth | | | | |
| Cold start to first frame | | | | |
| Frames on time (fling / spectrum) | | | | |
| Binary size | | | | |
| Blur, cross-fade, spectrum fidelity | | | | |
| Look vs master.html (1-5) | | | | |
| Accessibility tree | | | | |
| CJK / emoji / IME | | | | |
| Wayland CSD / scaling | | | | |
| Dev effort per screen (notes) | | | | |
| Licence | MIT/Apache | GPL-3 / royalty-free | MIT | MIT/Apache |

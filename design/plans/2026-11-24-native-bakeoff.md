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
| Idle PSS / CPU | 404.6 MiB stable / 471.2 peak; 1.83% mean CPU; load 1.10 | 75.7 / 75.7 MiB; 0.07%; load 1.30 | 102.8 / 102.9 MiB; 0.13%; load 1.75 | 126.4 / 126.7 MiB; 0.26%; load 1.84 |
| Fling PSS / CPU | 398.7 / 398.7 MiB; 0.88% mean CPU; load 1.00 | 77.1 / 77.1 MiB; 16.96%; load 1.44 | 102.9 / 102.9 MiB; 36.52%; load 1.79 | 127.1 / 127.1 MiB; 2.86%; load 2.45 |
| Now Playing + spectrum PSS / CPU | 419.3 / 419.5 MiB; 6.57% mean CPU; load 1.75 | 76.5 / 78.1 MiB; 10.47%; load 2.13 | 103.8 / 104.0 MiB; 4.51%; load 1.56 | 129.4 / 129.5 MiB; 0.15%; load 3.38 |
| 50 cycles growth | 462.0 MiB stable after cycles (+57.4 MiB from idle); load 1.36 | 77.3 MiB stable (+1.6); load 1.87 | 103.8 MiB stable (+1.0); load 1.61 | 134.1 MiB stable (+7.7); load 1.29 |
| Cold start to first-frame proxy | 3.168 s to WebDriver visible-state acknowledgement; load 1.10 | 0.355 s after-render acknowledgement; load 1.00 | 0.360 s to albums acknowledgement; load 1.41 | 3.661 s to albums acknowledgement; load 1.74. Separate traced first-present: 279.67 ms; load 1.23. |
| Frames on time (fling / spectrum) | Fling rAF 62.27 Hz, 100% on-time, p95 17 ms; load 1.00. Spectrum 49.8 fps over 121.2 s; load 1.75. Compositor presents unavailable. | No compositor presentation feedback captured; max scenario load 2.13. | No comparable feedback in `no_vsync` mode; load 1.79. Default-vsync attempt stalled after fling in DRM sync wait and was abandoned. | Separate trace: 35.67% of 171 fling intervals on time at 180 Hz, median 39.84 ms; load 1.23. No spectrum presentations. |
| Binary size / clean release build | 25.2 MiB stripped; clean build time not measured in this pass (prior incremental 2m44 had no load trace). | 19.97 MiB stripped; clean release 220.16 s, max load 6.97. | 17.73 MiB stripped; clean release 185 s, max load 4.57. | 28.13 MiB stripped; clean release 266.87 s, sampled build load remained below 8 (exact maximum not retained). |
| Blur, cross-fade, spectrum fidelity | Playing spectrum and cover shown; blur / theme cross-fade not timed | Rust pre-blur + 84% scrim; 320 ms token cross-fade; 64 synthetic bands; timing/present rate unmeasured | Rust downscaled pre-blur; 320 ms palette interpolation; 64 bands capped at 60 Hz | 32×32 downsample + Rust Gaussian pre-blur; 320 ms theme transition; 64 synthetic bars; trace saw no spectrum presents |
| Look vs master.html (1–5) | 4/5, light screenshots reviewed; no paired master render | 2/5; simplified shell, icons and controls | 2/5 provisional; integrated title bar and floating Jump missing | 2/5 subjective; recognizable shell/grid/player, simplified density and controls |
| Accessibility tree | Not inspected | AT-SPI tree observed; entry lacks editable-text interface; no full screen-reader audit | No app AT-SPI tree; no AccessKit/AT-SPI integration in dependency tree | Labelled AT-SPI tree; upstream action activation remains TODO |
| CJK / emoji / IME | CJK visible; emoji and IME not tested | CJK/accented text and monochrome emoji; selection works; IME untested | Japanese/accented text and monochrome emoji rendered; IME untested | Japanese and monochrome emoji render; selection works; IME composition unverified |
| Wayland CSD / scaling | Mutter accepted a 1920x1200@180 monitor request; actual mode, CSD and fractional scaling not verified | Frameless window/app ID and 900×600 resize observed; compositor fractional scaling untested | Toolkit decorations; fractional protocol binding verified at 100%; move/resize and non-100% scaling unproved | App ID, drag and right-edge resize verified; fractional scaling unverified |
| Dev effort per screen (notes) | Existing Svelte screens; proof adapter reused. Release required `custom-protocol` to embed UI. | Markup made shell quick; responsive layout and viewport binding fought fling; page reads remain synchronous; local cover cache. | Shell/pages quick to sketch; styling, virtualisation, focus, artwork and protocol needed bespoke work; paging blocks UI thread. | Backend/state reuse direct; custom CSD, virtual windows, momentum, artwork cache, pre-blur and Jump focus needed bespoke work. |
| Licence | MIT/Apache | Slint 1.17.1 GPL-3.0-only option is compatible; workspace cargo-deny rejects it and some transitive licences | iced 0.13.1 MIT; GPL-compatible; transitive BSD-2-Clause/BSL-1.0 allowed by spike policy | Dioxus Native MIT OR Apache-2.0; GPL-compatible; workspace cargo-deny rejects two transitive allowlist entries |

### Neutral measurement notes

The four runtime columns use `tools/bench/run.py` and the same command sequence: open Albums, idle 15 s, fling 10 s, Now Playing with spectrum for 120 s, 50 Jump/Now Playing open/close cycles, then a 10 s post-cycle sample. Each run requested a **1280×800 app window** on private headless Mutter at **1920×1200@180 Hz**. The Blitz Wayland trace reported a 5,555,556 ns refresh interval (180 Hz). Every completed runtime run had maximum sampled system load below 8: Tauri 1.75, Slint 2.13, iced 1.79, Blitz 3.38; all scorecard runtime values are eligible.

PSS is the summed `smaps_rollup` PSS of the launched app process tree. Stable values are the median of the last five one-second samples of each scenario; CPU percentages are percentages of one logical CPU. “First-frame proxy” is the harness's UI-state acknowledgement, except the separately marked Blitz compositor presentation. WebKit and Slint/iced did not expose presentation feedback in these runs. The Tauri UI uses its 8,000-album / 100,000-track mock fixture; the native spikes use the shared local mirror (8,003 albums / 100,006 tracks). No live music server was contacted.

The iced app's 1440×900 source default was overridden to 1280×800 only for its neutral release build and measurement; the source edit was reverted afterward. Its selected neutral run uses `ICED_PRESENT_MODE=no_vsync`, matching the spike's own capped benchmark. A separate default-present attempt stalled in `drmSyncobjTimelineWait` after fling and did not complete, so it contributes no scorecard numbers. Fresh Iced and Blitz builds regenerated their `Cargo.lock` files to resolve spike dependencies missing from the committed lockfiles; those generated lock updates were reverted after the builds. The measured binaries therefore use the fresh Cargo-resolved graphs from those builds, while the worktrees are left clean.

### Differences from spike-reported measurements

- **Tauri:** the earlier scorecard used 1920×1200 app-window runs. This neutral pass uses 1280×800; it also supplies the first load-eligible active-spectrum measurement (49.8 received/drawn fps, load 1.75). The previous 50-cycle stripped run was load-ineligible; this pass completed at load 1.36.
- **Slint:** its corrected self-run reported 63.0 MiB stable idle, 75.7 MiB peak fling, 65.2 MiB stable / 77.1 MiB peak during Now Playing, and a 169 ms after-render acknowledgement. The neutral run measured 75.7 MiB idle, 77.1 MiB fling, 76.5 / 78.1 MiB in Now Playing, and 355 ms. Both binaries are 20,940,432 bytes, but their SHA-256 values differ: the self-run artifact is `e225987b…` and this neutral-build artifact is `97b73aca…`. The neutral and self-run CSVs use the same app window and cover fixture; the available evidence does not isolate why the PSS/startup values differ.
- **iced:** its own capped run used a 1440×900 window; this neutral run used 1280×800. It measured 102.8 MiB idle versus 103.4, 36.52% fling CPU versus 47.51%, 4.51% spectrum CPU versus 5.37%, and +1.0 MiB after cycles versus +2.4 MiB. The smaller render area is a possible contributor to the CPU difference; its effect was not isolated. Both runs used `no_vsync` and a 60 Hz update cap.
- **Blitz:** its self-run used two local JPEGs; the neutral run supplied five shared JPEG fixtures. Neutral PSS was higher by 6.3 MiB idle, 6.5 MiB fling, 5.8 MiB during Now Playing, and 6.6 MiB after cycles. The different fixture count may account for some of that difference; its contribution was not isolated. The neutral trace recorded 35.67% on-time fling intervals and no spectrum presentations; the self-run also reported no spectrum presentations and a median 43.88 ms redraw callback interval. Fling CPU was 2.86% here versus 44.00% in the self-run; the difference is unresolved. The neutral trace confirms delayed presentation intervals, but does not isolate their effect on CPU. Neutral first-frame acknowledgement was 3.661 s versus the self-run's 232 ms acknowledgement; its separate first presentation was 279.67 ms. The neutral run's slow acknowledgements are reflected in the 16-minute full scenario duration.

### Reproducibility artifacts and screenshots

Neutral CSV, JSON, and Markdown summaries are in `bench-results/{tauri-neutral,slint,iced,blitz}.{csv,json,md}`. The intrusive compositor trace and parsed intervals are in `bench-results/blitz-pacing/`; its results are not used for PSS or CPU. The existing Tauri screenshots were recaptured at 1280×800: `tools/bench/screenshots/tauri-albums.png` and `tools/bench/screenshots/tauri-now-playing.png`. Spike screenshot paths in their worktrees: Slint `/home/trevor/Development/worktrees/patina-player-slint/spikes/slint/proof/{comparison.html,albums-dark.png,albums-light.png,now-playing-dark.png,now-playing-light.png}`; iced `/home/trevor/Development/worktrees/patina-player-iced/target/iced-spike/{albums-dark.png,albums-light.png,playing-dark.png,playing-light.png}`; Blitz `/home/trevor/Development/worktrees/patina-player-blitz/spikes/blitz/proof/{comparison.html,immersive-lyrics-dark.png,immersive-lyrics-light.png}`.

### Findings

- Neutral stable idle PSS was 404.6 MiB for Tauri, 75.7 MiB for Slint, 102.8 MiB for iced, and 126.4 MiB for Dioxus Native/Blitz; all runs had maximum load below 8.
- Neutral spectrum CPU means were 6.57%, 10.47%, 4.51%, and 0.15%, respectively. The Blitz trace observed no spectrum presentation events.
- The traced Blitz fling reported 180 Hz presentation feedback, with a median interval of 39.84 ms and 35.67% of intervals within 1.5 refresh periods.
- The default iced present-mode run stalled after fling; the completed iced column is the documented `no_vsync` configuration.

## Recommendation (Benchy, 2026-11-25) — awaiting Trevor's decision

**Slint.** On the neutral pass it is the lightest (75.7 MiB idle vs 404.6 for today's app, 5.3x),
flat over 50 open/close cycles (+1.6 MiB), first frame in ~0.36 s (today: 3.2 s), and the only
native contender with a working AT-SPI tree. Its 2/5 look score reflects spike shortcuts (shared
fixture art, simplified controls), not toolkit limits.

Costs to accept:
1. Licence: Slint's open-source option is GPL-3.0-only, so the shipped app becomes effectively
   GPL-3.0-only (still open source forever; no upgrade path to a future GPL v4).
2. Slint's compiled `.slint` code generates `unsafe`; allow it only inside the one generated
   module, keep `forbid(unsafe_code)` on all hand-written code.
3. Still to prove early in the port: integrated themed title bar with edge resize, presentation
   pacing at 180 Hz, spectrum CPU (10% vs iced's 4.5%; expected to drop with a canvas-style
   path), IME.

Fallback: **iced** (MIT, pure Rust): 102.8 MiB idle, lowest spectrum CPU, but no accessibility
tree, no safe frameless resize, and its default present mode stalled in this harness.
**Dioxus Native** is not ready: alpha, 35.7% of fling frames on time, spectrum not presented.

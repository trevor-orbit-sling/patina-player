# Phase N.5 native Settings

This index covers the production Slint shell. Each image is a Mutter window capture from an isolated Wayland session with its own PipeWire null sink, keyring and player profile. The connected account is the development Navidrome on loopback.

| Surface | Light, 1280×800 | Dark | Black | Light, 1744×921 | Dark | Black |
| --- | --- | --- | --- | --- | --- | --- |
| General | [Light](general-light-1280x800.png) | [Dark](general-dark-1280x800.png) | [Black](general-black-1280x800.png) | [Light](general-light-1744x921.png) | [Dark](general-dark-1744x921.png) | [Black](general-black-1744x921.png) |
| Playback | [Light](playback-light-1280x800.png) | [Dark](playback-dark-1280x800.png) | [Black](playback-black-1280x800.png) | [Light](playback-light-1744x921.png) | [Dark](playback-dark-1744x921.png) | [Black](playback-black-1744x921.png) |
| Now Playing preferences | [Light](now-playing-light-1280x800.png) | [Dark](now-playing-dark-1280x800.png) | [Black](now-playing-black-1280x800.png) | [Light](now-playing-light-1744x921.png) | [Dark](now-playing-dark-1744x921.png) | [Black](now-playing-black-1744x921.png) |
| Shortcuts | [Light](shortcuts-light-1280x800.png) | [Dark](shortcuts-dark-1280x800.png) | [Black](shortcuts-black-1280x800.png) | [Light](shortcuts-light-1744x921.png) | [Dark](shortcuts-dark-1744x921.png) | [Black](shortcuts-black-1744x921.png) |
| About | [Light](about-light-1280x800.png) | [Dark](about-dark-1280x800.png) | [Black](about-black-1280x800.png) | [Light](about-light-1744x921.png) | [Dark](about-dark-1744x921.png) | [Black](about-black-1744x921.png) |
| Styles | [Light](styles-light-1280x800.png) | [Dark](styles-dark-1280x800.png) | [Black](styles-black-1280x800.png) | [Light](styles-light-1744x921.png) | [Dark](styles-dark-1744x921.png) | [Black](styles-black-1744x921.png) |
| Conversion report | [Light](report-light-1280x800.png) | [Dark](report-dark-1280x800.png) | [Black](report-black-1280x800.png) | [Light](report-light-1744x921.png) | [Dark](report-dark-1744x921.png) | [Black](report-black-1744x921.png) |
| Ctrl+Shift+D overlay | [Light](overlay-light-1280x800.png) | [Dark](overlay-dark-1280x800.png) | [Black](overlay-black-1280x800.png) | [Light](overlay-light-1744x921.png) | [Dark](overlay-dark-1744x921.png) | [Black](overlay-black-1744x921.png) |
| Action toast | [Light](toast-light-1280x800.png) | [Dark](toast-dark-1280x800.png) | [Black](toast-black-1280x800.png) | [Light](toast-light-1744x921.png) | [Dark](toast-dark-1744x921.png) | [Black](toast-black-1744x921.png) |

## Parity checklist

| Surface | Reference and behaviour | Keyboard, states and action proof |
| --- | --- | --- |
| General | Start paused at the saved queue position, background notifications, close-to-background while playing, audio cache limit, audio/cover usage, confirmation before clearing. Uses the same pp-app preferences as the Tauri shell. [General.svelte](../../../app/src/lib/settings/General.svelte) | Tab reaches the restore switch. The walk changes each preference, cancels a clear, confirms another, checks its toast, then forces a failed preference write and verifies the prior value. [Confirmation](confirm-clear-1280x800.png) · [Write failure](save-error-1280x800.png) · [Loading](fixture-loading-general-1280x800.png) |
| Playback | System default and named outputs, four ReplayGain modes, preamp, fallback and peak clipping. Server-specific Original or conversion with format offers, bitrate, retry, next-song and current-song actions. Parametric EQ, AutoEQ import, three crossfade curves, smart album fades and play/pause/seek durations operate through the running pp-audio player. [Playback.svelte](../../../app/src/lib/settings/Playback.svelte) · [QualityPanel.svelte](../../../app/src/lib/components/QualityPanel.svelte) | Tab reaches Look again, then the outputs, gain, quality, fades and filters. Verified independent default and named-device ReplayGain, both gain sliders, clipping prevention, a 256 kbps server default, all four fade durations, a 350 Hz imported filter, and immediate/deferred changes on a paused dev stream. The core restart test verifies persistence and rejection of invalid DSP. [Quality during playback](quality-playing-1280x800.png) · [Fades](fades-1280x800.png) · [Equalizer](equalizer-1280x800.png) · [Long device name](fixture-worst-playback-1280x800.png) · [No server](fixture-empty-playback-1280x800.png) · [Failed output save](output-save-error-1280x800.png) |
| Now Playing preferences | Spectrum with reduced-motion default, independent transport/mini-player and expanded progress styles, Split/Immersive lyrics default. Writes the reference preference keys. The compact player reflects progress changes immediately. The Svelte settings route has a placeholder for this tab. [Settings route](../../../app/src/routes/settings/+page.svelte) · [Quality and lyrics design](../../../design/plans/2026-11-24-quality-and-lyrics.md) | Tab reaches the spectrum switch. The walk persists spectrum, progress and lyrics choices. Empty media still permits editing these preferences. [Loading](fixture-loading-now-playing-1280x800.png) · [Save error](fixture-error-now-playing-1280x800.png) |
| Shortcuts | Read-only list of the native shell and control bindings. The Svelte settings route reserves this tab for desktop integration. [Settings route](../../../app/src/routes/settings/+page.svelte) | The tab strip supports Left/Right, Home and End. Tab continues past the static list into the transport. This page has no I/O or data-dependent error state. [Focused tab](keyboard-tabs-1280x800.png) · [Long playing title](fixture-worst-shortcuts-1280x800.png) |
| About | Version and available revision, Slint version, server/API/extensions, sync status and timestamp, cache, stream/output, per-process and total PSS, last 200 log lines. Copy, refresh, open log folder and export ZIP. [About.svelte](../../../app/src/lib/settings/About.svelte) | Tab reaches Copy diagnostics. The clipboard check appends 230 CJK/emoji log lines with a fake token and verifies exactly the most recent 200 with the token redacted. The ZIP opens and contains diagnostics and redacted logs. The folder handler receives the private log directory. Restarting without the proof keyring produces a real sync failure. [Sync error](sync-error-1280x800.png) · [Empty](fixture-empty-about-1280x800.png) · [Loading](fixture-loading-about-1280x800.png) |
| Developer overlay | Ctrl+Shift+D toggles the overlay globally. Release builds gate the chord on About’s opt-in. Open overlays report frames, longest frame interval, player event rate, PSS and recent native intent timings with count, failures, p50 and p95. Reset clears the timing table. [Overlay.svelte](../../../app/src/lib/debug/Overlay.svelte) | Exercised the actual chord in Mutter and the Hide button. It opens over the active page without taking focus. The reported numbers are live samples from a busy host. [Overlay](overlay-dark-1280x800.png) |
| Toasts | Successful cache, quality, AutoEQ, diagnostics and style actions use the existing single dismissible shell toast. Core errors use the same notice surface. [Shell toast](../../ui/main.slint) | The walk confirms and dismisses action notices. The cache dialog and toast reflect completion of the underlying operation. [Success](toast-light-1280x800.png) · [Failure](save-error-1280x800.png) |
| Style import/export | Reads bounded local files, detects Patina or Symfonium, shows a paged conversion report, applies only after confirmation, and exports the current style to a new file. Fixed light/dark colour roles survive round-trip. The report identifies approximated fields, unavailable fonts and layout settings that the renderer preserves for export. The Svelte shell has no style import screen. [Style format and converter](../../../crates/pp-styles) | Tab reaches the file path, then Review, report pagination, Apply and export. The walk checks missing-file feedback, applies a converted Symfonium style, reopens the exported JSON and reviews a native style with a long multilingual name. [Read error](style-error-1280x800.png) · [Long style name](long-style-name-1280x800.png) · [Paged worst case](fixture-worst-styles-1280x800.png) |

## Reproduce

From the worktree root, run the light build and the production walkthrough. The 1280 walk includes preference readback and file actions. Set a new profile name for each run. The optional live stream check can reuse a **proof** profile whose library has populated.

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
just quick patina-player-native
cargo build -p patina-player-native
PP_HEADLESS_SIZE=1280x800 PP_SETTINGS_PROFILE=settings-walk-1280 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/settings/screens.py
PP_HEADLESS_SIZE=1744x921 PP_SETTINGS_PROFILE=settings-walk-1744 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/settings/screens.py
PP_HEADLESS_SIZE=1280x800 PP_SETTINGS_PROFILE=settings-walk-1280 PP_SETTINGS_STATES_ONLY=1 PP_SETTINGS_LIVE=1 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/settings/screens.py
PP_HEADLESS_SIZE=1280x800 PP_SETTINGS_PROFILE=settings-walk-1280 PP_SETTINGS_STATES_ONLY=1 PP_SETTINGS_OUTPUT_FAULT=1 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/settings/screens.py
cargo build -p patina-player-native --example settings-states
PP_HEADLESS_SIZE=1280x800 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/settings/capture_states.py
```

[The model fixture](states.rs) holds the production page components in loading, empty, error or worst-case states. Its screenshots use the `fixture-` prefix. They supplement the production walkthrough and have no backend. The input driver confirms typed export paths by reading the selection back from its private clipboard. The log-folder check substitutes a recording handler for the external file manager inside the private profile. The production proof uses the real system clipboard on the private Wayland seat.

## Integration limits

The expanded Now Playing renderer, mini-player, and browse pages are separate N.5 slices. This branch publishes their preference keys and shared quality-picker body. Full imported Now Playing region, row, icon and list layouts need those renderers to consume the stored style document. The conversion report names those fields. Release gating was checked in source. The headless walkthrough uses the debug binary. The synthetic capture covers transient states without inducing disk, network or audio failures outside the private profile.


## Validation

`git merge main` reported `Already up to date.` against `e31898a`. The single locked `just check` passed formatting, workspace Clippy, 96 Rust tests (12 ignored), cargo-deny, Svelte checking and the static build. Cargo-deny reported `advisories ok, bans ok, licenses ok, sources ok`. Svelte reported `0 errors and 0 warnings`. The final output-selection rollback and standalone state fixture also passed the scoped native Clippy and test recipe. The debug build was used throughout.

[Capture log with file names and host load](captures.tsv). None of the visible memory or timing samples are benchmark results.

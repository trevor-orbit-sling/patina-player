# Patina Player roadmap

A desktop music player for Subsonic servers (Navidrome first). Part of the PATINA family.
Inspired by Symfonium, and says so in the README. Not affiliated with it.

Status: draft for Trevor's review, 2026-11-24. No code yet.

## Purpose

Bring the things people love about Symfonium on Android to a real desktop app:
an instant library, deep colour theming that follows the music, shareable styles,
and audiophile playback. Then add what only a desktop can do well: keyboard-first
navigation (Ctrl+K Jump), multi-pane layout, drag and drop, and media-key/MPRIS integration.

## Current State

- Repo `~/Development/patina-player` (formerly `deskfonium`).
- `research/symfonium-findings.md`: Symfonium's theming, now-playing, list and playback options,
  read from Trevor's Pixel 8a. Screenshots and UI dumps in `research/symfonium/`.
- `research/symfonium-styles/`: 6 public style files from styles.symfonium.app plus one icon-pack APK.
  These are third-party works. Keep them out of the public repo; use them as local test fixtures only.
- Symfonium style format (observed):
  - Colour theme: plain JSON, `{name, id, imported, schemes: {light: {...}, dark: {...}}}` with the
    27 Material 3 colour roles as `#RRGGBB` or `#AARRGGBB`.
  - Now playing / application style: `{name, type: "nowplaying"|"application", id, version, appVersion, style}`
    where `style` is a JSON string with sections `i`, `a` (appearance), `d` (display). Some values are
    JSON strings again (e.g. `now.playing.page.configuration` holds compact/portrait/landscape configs,
    ~1,400 fields). Seed colours are signed ARGB ints.
  - Icon packs are Android APKs. Not convertible in v1.
- PATINA components available locally (`~/Personal/patina-repos`, private, GPL-2.0-or-later):
  - `patina-codecs/pod-codecs`: integer-only MP3, FLAC, AAC-LC. no_std, 16-bit output, 44 `unsafe` sites.
  - `patina-groove/pod-player`: iPod playback engine, gapless, waveform analyser, lyrics, art. Built for
    the iPod's codec chip and ring buffer; the analyser and DSP ideas port, the engine mostly does not.
  - `patina-core` DSP (EQ), `patina-xfade`, `patina-eq`, `patina-headphones`: candidates for reuse.
  - Trevor will make these public later. Until then, depend on them by local path; public builds must not.
- Toolchain on this machine: Rust 1.95, Node 22, pnpm 10, WebKitGTK 4.1 2.54.

## Target State

- v0.1: Trevor uses Patina Player as his daily desktop player against his Navidrome server.
- v0.2: Styles can be built in the app, saved, shared and imported, including converted Symfonium styles.
- v0.3: A community style gallery and the remaining Symfonium favourites.
- Every release ships as AppImage, .deb and .rpm, built by one command, GPL-3.0-or-later.

## Principles

1. **Safe by construction.** Every crate we write has `#![forbid(unsafe_code)]`. Dependencies are checked
   with `cargo deny` (licences, advisories) and reviewed before adding. The webview gets a strict CSP,
   loads no remote code, and can only call the typed commands we expose (Tauri capabilities allowlist).
   Passwords live in the system keyring, never in config files or logs.
2. **Rust owns the truth.** Network, database, audio, colour maths and style conversion are Rust.
   The Svelte/TypeScript front end only renders state and sends intents.
3. **Instant beats clever.** Browsing and search read the local database, never the network. Any
   interaction that takes over 100 ms shows progress; scrolling never drops below 60 fps on 100k tracks.
4. **Near-native feel.** System font stack by default, native window controls on GNOME/KDE, real
   keyboard focus, right-click menus, drag and drop, no web-page tells (text selection on chrome,
   rubber-band scroll, hover-only controls).
5. **Theming is data.** Every colour, radius, font and layout choice comes from a versioned style
   document. The UI never hard-codes a colour. That is what makes import, export and conversion possible.
6. **Never write to the real server by accident.** Development and tests run against a local Navidrome
   container. Writes to Trevor's server (scrobbles, stars, playlists, saved queues) need an explicit setting.

## Architecture (default choices)

```text
patina-player/
  crates/
    pp-subsonic   Subsonic + OpenSubsonic client (reqwest, rustls). Token auth or apiKey.
    pp-library    SQLite mirror of the server library (rusqlite), FTS5 search, incremental sync.
    pp-audio      Stream cache, decode, resample, gapless queue, ReplayGain, DSP, output (cpal/PipeWire).
    pp-theme      Material 3 colour engine (material-colors crate) + style documents + CSS token export.
    pp-styles     Style format, validation, Symfonium converter, conversion report.
    pp-desktop    MPRIS (mpris-server/zbus), notifications, tray, single instance.
  app/            Tauri 2 shell (Rust) + Svelte 5 + TypeScript front end, plain CSS custom properties.
  packaging/      AppImage, deb, rpm via Tauri bundler; desktop file, icons, AppStream metadata.
```

Decoder: Symphonia (safe Rust, many formats, 24-bit) behind a `Decoder` trait.

## Execution model

- Each phase item becomes a task with its own worktree, branch, done condition and proof method.
- Backend and plumbing go to Codex/Pi workers (Astra, Sol, Terra, Luna). Hard, stateful work
  (audio engine, sync) goes to Sol at high effort. UI direction, theming visuals and the now-playing
  screens go to Fable 5.2 using ui-craft.
- Workers commit each slice. A task is done only when its proof is attached: test output, screenshots
  from the running app, or a readback. Benchy (this workspace) reviews and merges.
- Workers never share a checkout. Two workers never own the same crate at the same time.

---

## Phase 0: Foundations and risk spikes

Goal: prove the three riskiest bets before building features on them.

User stories:
- As Trevor, I want to know early whether a Tauri app can feel native on Linux, so that we do not
  discover a dead end after building the UI.

Behavior:
- Workspace, licence (GPL-3.0-or-later), `cargo deny`, `forbid(unsafe_code)` lint, CI-equivalent `just check`.
- Local Navidrome container seeded from PATINA's `test-corpus` plus a generated 100k-track library.
- Packaging works from day one: an empty window ships as AppImage, deb and rpm.
- Spike A, list speed: virtualised track list of 100k rows in WebKitGTK.
- Spike B, colour: extract a palette from cover art in Rust, push CSS tokens, animate the change.
- Spike C, audio: stream two tracks from Navidrome and play them gaplessly.
- ui-craft direction: `DESIGN.md` and a live master UI page (Fable 5.2).

Pseudocode:
```text
spike A: render list(100_000 rows) with windowing (rows in view + overscan)
         measure frame times during scripted fling scroll for 10 s
spike B: on track change -> rust: decode cover -> quantize (Celebi) -> score -> seed
         -> scheme(variant, contrast, mode) -> token map -> emit("theme", tokens)
         ui: set CSS custom properties on :root inside one requestAnimationFrame
spike C: fetch(track1), fetch(track2) into cache -> decode both -> write PCM back to back
         -> assert no gap and no click at boundary
```

Definition of done:
- `just check` passes: build, clippy with no warnings, tests, `cargo deny check`.
- AppImage, deb and rpm build with one command, and each installs and launches on Fedora (rpm, AppImage)
  and in an Ubuntu container (deb).
- Spike A: 95th-percentile frame time under 16.7 ms while scrolling 100k rows.
- Spike B: theme change from new cover to fully applied in under 150 ms, with no visible flash.
- Spike C: a gapless test album (sine wave split across tracks) plays with no gap or click.
- DESIGN.md and master UI page exist and Trevor has approved the direction.

Proof method:
- `just check` output; install logs for each package format; screenshot of the running window.
- Frame-time log from a scripted scroll; screen recording of the theme change.
- Captured PCM around the track boundary compared against the source (sample-exact).
- Trevor's approval recorded in `DESIGN.md`.

Validation:
- If spike A fails, stop and bring Trevor the options (canvas list, native list via GTK) before Phase 1.

Design guidance:
- Layout: left sidebar (library sections, playlists), centre browser, right queue panel (collapsible),
  bottom transport bar with cover, title, waveform progress, volume.
- Interaction: everything reachable by keyboard; Ctrl+K opens Jump from anywhere.
- Responsive: usable from 900x600 up to ultrawide; the queue panel collapses below 1200 px wide.
- Accessibility: visible focus rings tinted from the theme; contrast checked for every palette variant.
- Visual tone: calm, dense, album art first. Colour comes from the music, not from chrome.

---

## Phase 0 results (2026-11-24)

- Colour engine: 525/540 reference schemes exact; 15 documented upstream differences (2025 Expressive dark). 13 ms cover-to-tokens.
- Gapless audio: FLAC sample-exact across track joins; seek within 0.003 ms.
- List speed: 100k-row table and 10k-album grid >= 99.67% frames on time at 60 Hz (rule revised: a frame is late if > 1.5x the idle interval; WebKit rounds rAF deltas to whole ms, so p95 < 16.7 ms was unmeasurable).
- Refresh rate: WebKitGTK 2.54 defaults pages to 60 Hz. Disabling the WebKit feature `PreferPageRenderingUpdatesNear60FPS` gives 180 Hz on Trevor's display, but the `webkit2gtk` Rust crate has no safe binding for `Settings::set_feature_enabled`. Decision (Trevor, 2026-11-24): not pursued; 60 Hz is fine. Revisit only if the binding lands upstream on its own.
- Packaging: AppImage (111 MiB, bundles WebKitGTK), deb and rpm build and install; Navidrome dev server seeded with 100,006 tracks.
- Design: DESIGN.md + master.html (Fable 5.2, ui-craft), proven in Chromium; WebKitGTK proof due in Phase 1.

## Phase 1: v0.1 Daily driver

Progress: 1.1, 1.2, 1.5, 1.7, 1.8 backends merged; app shell merged. Title bar manually checked by Trevor on his live GNOME desktop (drag, maximise, resize, minimise, close) on 2026-11-24.

### 1.1 Server connection

Goal: connect to one or more Subsonic servers safely.

User stories:
- As a Navidrome user, I want to sign in once, so that the app reconnects on every launch without asking.

Behavior:
- Add server: URL, username, password. Detect OpenSubsonic extensions with `getOpenSubsonicExtensions`.
- Auth: OpenSubsonic `apiKey` when supported, otherwise salted token (`t`, `s`). Never plain `p=`.
- Password stored in the Secret Service keyring. HTTPS by default; plain HTTP needs an explicit toggle
  with a warning. Self-signed certificates need an explicit trust step showing the fingerprint.

Pseudocode:
```text
add_server(url, user, pass):
  ping = GET /rest/ping (token auth)
  require ping.status == ok else show server error text
  ext = GET /rest/getOpenSubsonicExtensions (optional)
  keyring.store(server_id, pass or apiKey)
  db.save(server{url, user, ext, auth_mode})
```

Definition of done:
- Sign-in works against the local Navidrome; wrong password, unreachable host and bad certificate each
  show a specific message.
- No password appears in config files, logs or crash reports (grep proof).

Proof method:
- Integration tests against the container; `grep -r` of the config and log directories for the test password.

Design guidance:
- Layout: a single centred welcome card on first run, later a Servers page in Settings.
- Interaction: test the connection inline before saving; show the server version and extensions found.
- Accessibility: errors announced and tied to the field they concern.
- Visual tone: plain and reassuring; this is the first thing a new user sees.

### 1.2 Library sync

Goal: a local mirror that makes browsing instant and works offline.

User stories:
- As a user with 100k tracks, I want search and browsing to be instant, so that the app never feels like a web page.

Behavior:
- Full sync on first connect, then incremental (Navidrome `getIndexes` `ifModifiedSince`, album list by
  newest/changed, OpenSubsonic fields where present). Runs in the background with progress.
- Stores artists, album artists, albums, tracks, genres, playlists, stars, ratings, play counts, ReplayGain,
  MusicBrainz IDs, multi-artist and multi-genre tags.
- FTS5 index over title, artist, album, album artist, genre, composer.

Pseudocode:
```text
sync(server):
  since = db.last_sync(server)
  for page in albumList2(type=newest|alphabetical, size=500):
    for album in page where album.changed > since:
      tracks = getAlbum(album.id)
      db.upsert(album, tracks)
  reconcile deletions every N syncs (compare id sets)
  db.set_last_sync(server, now)
  emit progress after each page
```

Definition of done:
- First sync of the 100k container library completes and the app stays responsive during it.
- An incremental sync after changing 10 albums on the server touches only those albums.
- Deleted albums disappear after reconciliation.

Proof method:
- Integration test with a counting proxy that records requests; sync timings logged.

### 1.3 Browse

Goal: albums, artists, genres, playlists and tracks in list or grid, sortable and filterable.

User stories:
- As a desktop user, I want sortable columns and grids I can resize, so that I can manage a big library.

Behavior:
- Pages: Home (recently added, recently played, favourites, random; sections editable later),
  Albums, Artists, Album Artists, Genres, Playlists, Tracks, Album and Artist detail.
- Each page has list or grid, grid size slider, sort, and a filter bar.
- Track table: resizable, reorderable columns, multi-select, right-click menu, drag to queue or playlist.
- Play next / add to queue / play now everywhere.

Definition of done:
- Each page renders from the local database with no network call (proof: network disabled).
- Settings per page persist across restarts.

Proof method:
- Playwright-over-WebDriver or tauri-driver UI tests per page; screenshots in light, dark and black modes.

Design guidance:
- Layout: header with title, counts, view toggle and sort; content below; filter chips under the header.
- Interaction: double-click plays, Enter plays, Space toggles play/pause unless a text field has focus.
- Responsive: grid columns follow window width; tables scroll horizontally only if columns exceed width.
- Accessibility: table is a real grid with arrow-key navigation and screen reader row labels.
- Visual tone: art-forward grids, quiet tables.

### 1.4 Jump (Ctrl+K)

Goal: get to anything in the library, or any action, in a few keystrokes.

User stories:
- As a keyboard user, I want to press Ctrl+K and type a few letters, so that I can play or open anything instantly.

Behavior:
- Opens from anywhere. Results grouped: Top hit, Artists, Albums, Tracks, Playlists, Genres, Actions
  (e.g. "Shuffle all", "Toggle dark mode", "Open settings: EQ").
- Enter opens, Shift+Enter plays now, Ctrl+Enter plays next, Alt+Enter adds to queue.
- Typo tolerant (FTS5 prefix + trigram fallback), diacritic insensitive, works for CJK titles.
- Remembers recent jumps; empty query shows them.

Pseudocode:
```text
on input(q) debounced 0 ms (local):
  results = library.search(q, limit per group) + actions.match(q)
  rank by: exact > prefix > recent use > play count > fuzzy
  render groups; keep selection on the same item when results refresh
```

Definition of done:
- First results appear within 30 ms of a keystroke on the 100k library.
- All shortcuts work; Esc closes and returns focus where it was.

Proof method:
- Benchmark test for search latency; UI test driving the keyboard flows; screenshot.

Design guidance:
- Layout: centred overlay, input on top, grouped results with art thumbnails, key hints on the right.
- Interaction: arrow keys move, Tab cycles groups, results never jump under the cursor.
- Accessibility: combobox and listbox roles, active descendant announced.
- Visual tone: fast and quiet; opens in under one frame with a short fade, no bounce.

### 1.5 Playback engine

Goal: gapless, accurate, audiophile-friendly playback from the server.

User stories:
- As a listener, I want albums to play without gaps at a consistent volume, so that live and classical albums sound right.

Behavior:
- Stream to an on-disk cache with range requests; play while downloading; seek anywhere once downloaded.
- Pre-fetch the next track; gapless switch at sample level.
- ReplayGain track/album/auto with preamp and clipping prevention; fallback gain for untagged files.
- Output via PipeWire/ALSA through cpal; choose output device; follow the system default when it changes.
- Queue: play now, next, add, reorder, remove, shuffle (with smart "don't repeat artists" option), repeat.
- Scrobble: `scrobble` "now playing" at start, submission at the played threshold (default 50% or 4 min).
  Writes only when enabled for that server.
- Transcoding cap per server (maxBitRate, format) for slow links.

Pseudocode:
```text
player loop:
  current = queue.head
  ensure cache(current) streaming; ensure cache(queue.next) prefetching
  decoder = open(cache(current)) ; resampler if rate != device rate
  for block in decoder: apply replaygain -> dsp chain -> output ring
  at end: if next decoder ready -> switch without draining ring (gapless)
  position = samples actually played by device, not decoded
```

Definition of done:
- Gapless test album plays sample-exact; seek lands within 10 ms of the target.
- ReplayGain values match a reference calculation for the test set.
- Unplugging the active output switches to the default device without crashing.

Proof method:
- Loopback capture tests (PipeWire null sink) comparing output PCM with expected PCM.

### 1.6 Now Playing and queue panel

Goal: a now-playing view that already looks like Symfonium's best defaults on a desktop.

User stories:
- As a listener, I want a beautiful full-window now-playing view, so that the app is pleasant to leave open.

Behavior:
- Expanded view (landscape layout): large cover, title/album/artist, waveform progress (Phase 2 adds the
  editor), controls, lyrics toggle, queue side panel.
- Compact bar at the bottom in normal view. Mini-player window (always on top, optional).

Definition of done:
- Matches the approved master UI page; all controls work by mouse and keyboard.

Proof method:
- Screenshots in three palette variants and three modes; keyboard walkthrough recording.

Design guidance:
- Layout: cover left two-thirds, info and controls right; queue slides over from the right edge.
- Interaction: click cover to toggle lyrics; scroll on volume changes volume; drag in queue reorders.
- Accessibility: progress is a slider with time announced; all icons have labels.
- Visual tone: cinematic but quiet; background is a soft blur of the cover or a solid surface.

### 1.7 Dynamic theming (Symfonium parity)

Goal: the full colour system Symfonium has, applied app-wide.

User stories:
- As a Symfonium fan, I want the same theme controls I use on my phone, so that the desktop feels like home.

Behavior:
- Theme mode: System light/dark, Light, Dark, Black, System light/black.
- Colour source: system accent (GNOME/KDE accent colour via the XDG portal), custom seed colour, custom theme.
- Palette style: TonalSpot, Neutral, Vibrant, Expressive, Rainbow, FruitSalad, Monochrome, Fidelity, Content.
- Colour spec: 2021 and 2025. Contrast: very low, low, default, high, very high.
- Now playing colour source: disabled, Material (scheme from cover), theme-mode colour, dominant, vibrant.
- Options: ignore background and surfaces; instant colour updates; corner radius; font.
- Colours applied as CSS custom properties for every Material 3 role.

Pseudocode:
```text
theme_tokens(settings, cover?):
  seed = match settings.source:
    system -> portal.accent_color ; custom -> settings.seed ; theme -> settings.custom_scheme
  if settings.now_playing_source != disabled and cover:
    seed = extract(cover, settings.now_playing_source)
  scheme = material.scheme(seed, settings.palette, settings.spec, settings.contrast, mode)
  if settings.ignore_surfaces: scheme.surfaces = base_scheme.surfaces
  if mode == black: scheme.background = scheme.surface = #000
  return css_vars(scheme) + radius + font
```

Definition of done:
- Every option changes the UI as expected, and the tokens for a fixed seed match material-color-utilities
  reference output for every variant, spec and contrast level.
- Theme follows the playing track within 150 ms.

Proof method:
- Snapshot tests of token output against reference vectors; screenshot grid (palette x mode) reviewed by Trevor.

Design guidance:
- Layout: Settings > Appearance mirrors Symfonium's order, with a live preview panel on the right.
- Interaction: chip rows like Symfonium; changes apply live; "Restore defaults" per section.
- Accessibility: contrast warnings when a custom theme fails WCAG AA for text roles.
- Visual tone: the settings page is itself a demo of the theme.

### 1.8 Desktop integration

Goal: behave like a native Linux media app.

Behavior:
- MPRIS (GNOME/KDE media controls, media keys, lock screen), with art and position.
- Desktop notifications on track change (optional). Tray icon with controls (optional).
- Single instance; `patina-player --play-pause` style CLI flags talk to the running instance.
- Remember window size, position, panel widths.

Definition of done:
- `playerctl` controls and reads the app; GNOME's media panel shows title, art and position.

Proof method:
- Script driving `playerctl status/next/metadata`; screenshot of the GNOME panel.

### 1.9 Packaging and release

Goal: one command produces signed, installable packages.

Behavior:
- `just release` builds AppImage, .deb, .rpm with desktop file, icons, AppStream metainfo, GPL-3.0 licence.
- Release checksums and signatures (minisign or GPG). GitHub release created only after Trevor approves.

Definition of done:
- Packages install, launch and uninstall cleanly on Fedora 45, Ubuntu 24.04 and Debian 13 containers/VMs.
- AppStream metainfo validates.

Proof method:
- Install logs and `appstreamcli validate` output; screenshot of the app launched from each.

### 1.10 Omarchy (Arch + Hyprland) support

Goal: Patina Player installs and feels at home on Omarchy (Arch Linux, Hyprland tiling compositor).

User stories:
- As an Omarchy user, I want to install from the AUR and have the app fit my tiling setup and theme, so that it feels native there too.

Behavior:
- AUR packages: `patina-player-bin` (from the release tarball/AppImage contents) and `patina-player` (builds from source). PKGBUILDs live in `packaging/aur/`; publishing to the AUR needs Trevor's approval.
- Hyprland: detect a tiling compositor (XDG_CURRENT_DESKTOP / HYPRLAND_INSTANCE_SIGNATURE); hide the minimise/maximise/close buttons there (the compositor owns window management) while keeping the header bar; no assumptions about window size or position; correct Wayland app id so Hyprland window rules can target `io.github.trevororbitsling.PatinaPlayer`.
- Theme: an optional "Omarchy theme" colour source that seeds the palette from the active Omarchy theme and follows it when the user switches theme.
- Media keys work through MPRIS (Omarchy binds them via playerctl).

Definition of done:
- Both PKGBUILDs build and install cleanly in an Arch Linux container (`makepkg -si`, `namcap` clean), and the app launches there under a headless compositor.
- On Hyprland the window shows no window buttons and tiles, floats and fullscreens correctly.
- `playerctl` controls the app on Hyprland.

Proof method:
- Arch container build/install logs and namcap output; Hyprland headless or nested session screenshots/logs; Trevor's manual check on an Omarchy machine if he has one.

---

## Phase N: Native UI on Slint

Goal: replace the Tauri/WebKit UI with a native Slint UI that matches DESIGN.md, at under
100 MiB idle, first frame under 300 ms and display-rate animation, reusing every backend crate.

User stories:
- As Trevor, I want the player to feel instant and use a fraction of the memory, without losing
  any feature or the look I approved.

Tracks (parallel where marked):

N.1 **App core extraction** (first; others build on it). Move the UI-agnostic glue from
`app/src-tauri/src` (player, server, library, settings, prefs, info, lyrics, covers, theme,
desktop, logging, diagnostics, spectrum) into `crates/pp-app`: a plain Rust API (async methods +
an event stream) with no Tauri types. `app/src-tauri` becomes a thin adapter over it and keeps
working unchanged for Trevor.
Done: Tauri app passes `just check` and the existing headless proofs on top of `pp-app`; `pp-app`
has no `tauri` dependency (`cargo tree -p pp-app | grep -c tauri` = 0).
Proof: check output, cargo tree, proof logs.

N.2 **Slint design system** (parallel with N.1). `crates/pp-ui` (Slint): tokens as globals fed
by pp-theme (all Material roles, modes, radius, density, motion durations), fonts (system +
bundled), Lucide icons, and every component on the master page in every state (buttons, chips,
segmented, switch, slider, fields, rows, tiles, menus, popovers, tooltips, toasts, dialogs,
scrollbars, focus ring). A `pp-ui-gallery` binary is the native master page.
Done: gallery renders every component and state in light/dark/black; screenshots side by side with
design/master.html reviewed by Trevor. Proof: gallery screenshots.

N.3 **Risk proofs** (parallel). Minimal Slint window proving on Trevor's GNOME Wayland and in
headless Mutter: integrated themed title bar with drag, double-click maximise, all-edge resize,
window menu; tiling-WM mode (no buttons); presentation pacing at 180 Hz (frame callbacks);
a 64-band spectrum at display rate under 3% CPU; IME composition (ibus) in a text field;
fractional scaling 125/150%; AT-SPI focus/activation.
Done: each item passes or has a documented workaround. Proof: logs, traces, screenshots;
Trevor's 1-minute manual check for drag/resize on the live desktop.

N.4 **Packaging without Tauri** (parallel). AppImage (appimagetool/linuxdeploy), deb
(cargo-deb), rpm (cargo-generate-rpm), AUR PKGBUILDs, desktop file, metainfo, minisign; licence
switch to GPL-3.0-only for the app; cargo-deny allows Slint's licence expression, BSD-2-Clause,
BSL-1.0, NCSA. Done: `just release` builds all formats from the native binary; install matrix
passes. Proof: install logs.

N.3 results (2026-11-25): drag, 8-way resize, double-click maximise, window menu, button layout + tiling mode, IBus engine, 125/150% scaling and AT-SPI all proven headless. Renderer: winit/Wayland + femtovg. Spectrum at 180 Hz cost 7.5% of a core (target 3% missed); decision (Benchy): spectrum updates capped at 60 Hz (3.3% measured at 60 Hz), redraw only the spectrum region, and it stays optional. Trevor's live check: spikes/native-risk/MANUAL.md.

N.5 **Screens** (after N.1 + N.2): shell, onboarding, browse pages + virtualised grid/table,
album/artist pages, Jump, queue panel, transport, Now Playing (balanced layout, waveform,
spectrum, lyrics Split/Immersive, quality picker, info popovers), settings (all tabs incl.
appearance, fonts, server, playback, general, about/diagnostics), dev overlay, MPRIS/desktop
hooks, style import. Each screen: parity checklist against the Tauri screen, keyboard walk,
states, worst-case data, light/dark/black screenshots.

N.6 **Switch-over**: native app becomes the default build; Tauri app removed after Trevor
uses the native one for a week without regressions.

### N.7 Shuffle, configurable (Trevor, 2026-11-25)

Goal: shuffle that feels random without clumps, with the behaviour chosen in Settings > Playback > Shuffle.

Settings (each with a one-line explanation in the UI):
- **Spread artists** (on): "Space each artist's songs evenly through the queue instead of bunching them." Spotify-style balanced shuffle: per-artist even spacing with random offset and jitter, replacing largest-group-first.
- **Spread albums** (on): "Avoid two songs from the same album close together."
- **Skip duplicates** (on): "Treat the same song by the same artist (e.g. album and best-of versions) as one."
- **Endless Shuffle all** (on): "Keep adding songs so Shuffle all never runs out."
- **Avoid recently played** (on, 3 days): "Don't bring back songs you heard recently." with a days choice (off, 1, 3, 7, 30).
- **Favour** (Off / Starred / Highly rated / Rarely played): "Give these songs a better chance of coming up."
- **Exclude genres** (chips, empty by default): "Leave these out of Shuffle all, e.g. Audiobook or Podcast."
- **Album shuffle** (off): "Shuffle whole albums and play each one in order (keeps gapless albums intact)."

Done: settings persist and take effect on the next shuffle; a property test over 10,000 shuffles of a skewed library shows no back-to-back same artist when avoidable, near-even spacing per artist (max gap / ideal gap within bounds), albums spread, every track used once, duplicates collapsed, recency and exclusions honoured; Shuffle all refills before the end. Proof: test output + screenshots of the Settings section.

### N.8 Scrobbling: Last.fm and ListenBrainz (Trevor, 2026-11-25)

Goal: full, reliable scrobbling to Last.fm and ListenBrainz, opt-in per service.
- ListenBrainz: user token pasted in Settings (validated with /1/validate-token), playing_now on start,
  single listen at the threshold, MusicBrainz recording/release IDs attached when tagged.
- Last.fm: desktop auth flow (auth.getToken -> user approves in the browser -> auth.getSession),
  session key in the keyring; track.updateNowPlaying and track.scrobble with the standard rules
  (track > 30 s; at 50% or 4 min, whichever first). App API key/secret: see decision below.
- Offline/failed scrobbles queue on disk and retry with backoff; batch submit (LB up to the API max,
  Last.fm up to 50); never double-submit (idempotent queue with ids).
- Avoid double scrobbles with Navidrome: Settings explains "Patina sends scrobbles itself" vs
  "Let my server do it" (Subsonic scrobble with the Plays write permission), choose one.
- Settings > Accounts (or Scrobbling): connect/disconnect, status, last sent, queue length, test.
Done: listens appear on both services from a test account, offline queue survives restart and
flushes, no duplicates in a 100-track replay test. Proof: API readbacks + test logs.

### N.9 Play similar / song radio (Trevor, 2026-11-25)

Goal: "Play similar" on any track, album or artist builds a radio from your own library that
flows well.
- Candidate sources (merged, weighted): ListenBrainz similar recordings and artists, Last.fm
  track.getSimilar / artist.getSimilar, Subsonic getSimilarSongs2 / getTopSongs from the server,
  same-genre and same-era neighbours from the mirror, your history (plays, skips, stars).
- Only tracks you have (resolved by MusicBrainz IDs, else normalised artist + title).
- Ordering: reuse the balanced spread (no artist/album clumps), keep energy/tempo continuity once
  local audio features exist (BPM, key, loudness, energy, computed from the audio cache), avoid
  recently played, endless refill.
- Results cached per seed; works offline from cache plus the mirror.
Done: radio from a seed gives >= 50 tracks with no back-to-back artist, measurable relatedness
(share of candidates from similarity sources vs filler) and a listening check by Trevor.

### N.10 For You page (Trevor, 2026-11-26)

A "For You" page in the sidebar directly under Home: personal shelves built from your own library
and history, refreshed daily, each shelf playable in one click and hidden when it would be empty.
- From local history (no network): **On repeat** (most played, last 30 days), **Rediscover**
  (starred or once-loved tracks not played in 3+ months), **Never played** (albums you own but
  haven't started), **This time last year** (what you played around this date a year ago),
  **Recently added, not yet played**.
- From N.9 similarity: **Daily mixes** (3-6 mixes, each clustered around a group of artists you
  play together, ~50 tracks, balanced spread), **Because you played X** (song radio seeds from
  recent favourites), **Artist radios** for your top artists.
- Each shelf shows why it exists in a short subtitle ("Albums you own but haven't played").
Done: shelves render from the dev history fixture and Trevor's own library, refresh at most daily,
play/queue actions work, empty shelves hide. Proof: screenshots + a test fixture of history.

### N.11 Custom top bar (Trevor, 2026-11-26: "all of the above")

- **Restyle:** a compact (~40 px) bar that blends with the page: transparent over content with a
  surface tint that fades in once the page scrolls under it; no hard divider; window buttons per
  the desktop layout; drag region everywhere that isn't a control.
- **Customisable contents:** right-click the bar (or Settings > Appearance > Top bar) to choose and
  reorder items: back/forward, Jump field (full or icon), server name + status dot, queue toggle,
  a compact now-playing pill (cover + title + play/pause), For You shortcut, settings. Sensible
  defaults; reset to defaults.
- **Now Playing variant:** a floating, translucent bar over the blurred art with only collapse,
  queue and a menu, fading out after a few seconds without pointer movement and back on movement
  or keyboard focus.
Done: all three behaviours work by pointer and keyboard, drag/maximise/resize still work, choices
persist; covered by `just native-interactions`. Proof: screenshots and the interaction run.

### N.12 Motion pass (Trevor, 2026-11-26: yes; Sol oversees)

Purposeful motion only (DESIGN.md motion rules, ui-craft S4.6): Now Playing opens with the cover
growing from the transport thumbnail (~250 ms); album tile cover glides into the album header
(~250 ms); tile hover lift (scale 1.02 + soft shadow, 120 ms); press squeeze 0.97 (120 ms); heart
pop on favourite; play/pause icon morph; menus/popovers/toasts fade+scale from their origin
(~150 ms); queue panel slide (220 ms). Instant on purpose: Jump, keyboard-initiated actions,
scrolling, sidebar page switches, table row hover. Reduced motion keeps fades only. Transform and
opacity only; never block input mid-animation; 180 Hz-smooth.
Done: each animation present in light/dark, interruptible, zero dropped input; CPU idle unchanged;
`just native-interactions` passes during playback. Proof: frame strips per animation + reduced-motion run.

### N.13 Tint artwork to theme (Trevor, 2026-11-27)

Optional duotone/gradient-map recolouring of album art so every cover matches the theme
(Omarchy or Material). Settings > Appearance: "Tint artwork to theme" (off by default), strength
(0-100%, blending the original colours back in), and where (everywhere / grids and lists only,
keeping Now Playing in true colour). Implementation: in Rust when covers are decoded/resized:
luminance -> three-stop ramp (background tone -> accent -> foreground), blended by strength,
cached per cover x theme revision; theme switches re-tint cached covers in the background; no
per-frame cost. Done: tinted covers in grids/rows/Now Playing match the active theme, scrolling
performance unchanged, toggling off restores originals instantly. Proof: screenshots with two
themes, scroll timing before/after.

### N.14 Play on: Google Cast, Sendspin, Snapcast (Trevor, 2026-11-27)

A "Play on" device picker in the transport and Now Playing (like Symfonium's), listing devices
found on the network, with queue, seek, volume, media keys and Now Playing state kept in sync while
casting, and a clean hand-back to local playback.
- **Google Cast:** mDNS discovery (_googlecast._tcp), CastV2 to the Default Media Receiver with the
  Subsonic stream URL (the device streams from the server; token-auth URL, transcode option when the
  device lacks the codec), metadata + cover, queue advance, seek, volume, status polling.
- **Sendspin** (Music Assistant's open multi-room protocol, technical preview): Patina acts as the
  source and streams its own post-DSP audio (gapless, EQ, ReplayGain, crossfade preserved) with clock
  sync; behind an "experimental" label until the spec settles.
- **Snapcast:** feed a Snapcast server (TCP/pipe stream source + JSON-RPC control, or Patina as the
  server if simpler) so multi-room Snapcast clients play in sync.
Done: each protocol discovered, plays, pauses, seeks, changes volume and track, recovers from the
device disappearing; proofs with real receivers where possible (Sendspin reference client and
snapclient in containers; Google Cast needs Trevor's device for the final check).

### N.15 Patina on the TV (custom Cast receiver)

Port the balanced Now Playing view to a Google Cast Custom Web Receiver. CAF handles media
commands. The TV follows the cover’s colours, shows queue or synced lyrics, and dims during
long pauses. With no custom App ID configured, the sender uses the Default Media Receiver.
Done: the build-free receiver renders playing, track crossfade, paused, idle, long metadata,
pale and dark covers at 1920×1080 and 1280×720. Track changes keep the layout fixed, text
contrast is at least 4.5:1 and the mock runs with local art and no console errors.
Proof: headless Chromium screenshots and contrast/geometry checks in `cast-receiver/proof/`.
Device registration, hosting and the separate on-TV check are described in `docs/CAST-RECEIVER.md`.

### Future: AI DJ (idea, Trevor 2026-11-25; not scheduled)

Similarity sources, cheapest first:
1. Server: Subsonic getSimilarSongs2 / getArtistInfo2 similar artists and getTopSongs (Navidrome uses Last.fm when enabled). No new infrastructure.
2. Open metadata: ListenBrainz similar artists/recordings (free, MusicBrainz IDs already in tags), genres, years, MusicBrainz tags.
3. Our own listening history: plays, skips, stars, time of day (already recorded).
4. Local audio analysis in Rust from the cached audio (we already decode and FFT): tempo/BPM, key, loudness, energy, brightness, stored per track; nearest-neighbour in SQLite. Later, optional ML audio embeddings (CLAP-style model via a pure-Rust runtime) for "sounds like".

DJ behaviour: build a set with an energy arc (warm-up, peak, cool-down), order by BPM/key compatibility, smart crossfades using the existing crossfade engine.

Voice DJ (opt-in, bring your own keys, stored in the keyring): an LLM writes a short intro/segue from track facts (artist bio, year, what was just played); ElevenLabs (or another TTS) speaks it; the audio engine ducks the music under the voice. Privacy note in the UI: titles and artist names are sent to those providers. Offline fallback: no voice, just the DJ sequencing.

---

### N.16 Casting settings (Trevor, 2026-11-27)

One "Casting" section in Settings instead of env vars and scattered toggles: TV screen choice (Patina, Patina with lyrics, Google standard), remembered devices and default output, Music Assistant / Sendspin pairing (code, status, forget), Snapcast server, stream format, and a "Find devices" refresh with a manual-address fallback.

- Done condition: every casting option in N.14/N.15 is reachable from Settings → Casting; env vars remain only as advanced overrides; pairing can be forgotten and redone from there.
- Proof method: headless screenshots of the section in each state; native interactions pass; mock receivers show the saved default being used on next launch.

### N.17 Control Music Assistant (Trevor, 2026-11-27, after launch)

Besides acting as a Sendspin source, let Patina drive Music Assistant through its WebSocket API: list MA players and groups, play/pause/volume per speaker, group and ungroup speakers, and send the current queue to an MA player. Needs an MA login token, stored in the system keyring.

- Done condition: from the Play on menu a user can pick an MA speaker or group, change its volume, and group two speakers, against a local MA container; failure states are explained in plain words.
- Proof method: Podman MA server with two virtual players; scripted test that groups, plays, changes volume and ungroups; screenshots.

### N.18 Music folders on this computer (Trevor, 2026-11-27)

A server stays the main experience; local folders are for people without Navidrome. First run offers "Connect a server" first and "Play music from a folder" second. A local library is a source like a server: same library views, Jump, shuffle, Now Playing, lyrics (embedded or .lrc beside the file), and theming.

Pseudocode:
- Settings → Library → Add folder (portal file chooser, read-only access).
- Scan: walk folders, read tags with a pure-Rust tag reader, embedded or folder.jpg/cover.* art, ReplayGain tags; store in the same SQLite mirror under a `local:` source; FTS5 search.
- Watch folders for changes (inotify) and rescan changed files only; manual "Rescan".
- Playback reads files directly (no network). Favourites, ratings and play counts stay local.
- Casting a local track: Patina serves that one file over the LAN on a random port with a per-session token, only while casting.
- Mixed mode: a server and folders side by side; the source switcher shows both.

- Done condition: a fresh user with no server adds a folder of 10,000 files and browses, searches, shuffles and plays within a minute of scanning; edits on disk appear without restarting; a server user sees no change unless they add a folder.
- Proof method: generated test library (tagged FLAC/MP3/Opus with art and .lrc), headless screenshots of onboarding and the library, scan timing with load recorded, interaction run, and a Chromecast mock test for local-file casting.

## Phase 2: v0.2 Make it yours

### 2.1 Style format

Goal: one versioned JSON format for colour themes, now-playing styles and full app styles.

User stories:
- As a user, I want to save and share my setup as one file, so that others can use it.

Behavior:
- `patina-style` JSON with `formatVersion`, `kind` (colors | nowPlaying | app), metadata (name, author,
  licence, source), and typed sections. JSON Schema published in the repo.
- Import validates strictly: unknown keys warned, out-of-range values clamped and reported, no code or
  remote URLs allowed (fonts and images must be embedded or system).

Definition of done:
- Round trip: export then import produces identical settings.
- Malformed and hostile files (huge, deeply nested, wrong types) are rejected cleanly with a message.

Proof method:
- Property tests for round trip; fuzz the importer with cargo-fuzz for 1 hour without panics.

### 2.2 Symfonium style converter

Goal: open a Symfonium style file and get the closest Patina Player style, with a clear report.

User stories:
- As a Symfonium user, I want to import my favourite community style, so that the desktop app matches my phone.

Behavior:
- Colour themes: full conversion (all 27 roles, light and dark).
- Application styles: theme settings (`a.*`) fully; list/grid/page settings (`d.*`) where a desktop
  equivalent exists.
- Now playing styles: map the landscape configuration (closest to desktop), falling back to portrait;
  strings, icon slots, cover options, progress style, background options.
- Report screen: Converted / Approximated / Skipped, with the Symfonium setting name for each.
- Icon packs (APK) are rejected with a friendly message.

Pseudocode:
```text
convert(file):
  doc = parse_json(file)
  if doc.schemes -> colors(doc)
  else style = parse_json(doc.style); sections i, a, d; parse nested JSON strings
  for each (key, value): rule = mapping_table[key]
     rule ? apply(rule, value) -> report.converted/approximated : report.skipped(key)
  return (patina_style, report)
```

Definition of done:
- All six sample files convert without errors; colour themes reproduce exactly; the report lists
  every skipped key.
- Side-by-side screenshots (phone vs desktop) for three styles reviewed by Trevor.

Proof method:
- Golden-file tests using the local samples (fixtures stay out of the public repo); screenshots.

### 2.3 Now Playing editor

Goal: Symfonium's now-playing customisation, with a live desktop editor.

Behavior:
- Layout regions (cover, info rows, controls, waveform, lyrics, queue) with order, alignment and margins.
- Text rows bound to fields (title, album, artist, year, format/bitrate, custom text) with size, style,
  alignment, line count and marquee.
- Cover options: shape/radius, shadow, transition, rotation (vinyl), no-crop, blur background.
- Icon slots on cover corners and rows, each with an action.
- Progress styles: bar, thick bar, waveform (sharp, smooth), with fallback.

Definition of done:
- Every option in the editor has a visible effect and persists in the style file.
- Editing is live with no reload.

Proof method:
- UI tests per option group; screenshot gallery of five contrasting presets.

Design guidance:
- Layout: live preview centre, grouped inspector on the right, presets strip on the left.
- Interaction: click an element in the preview to jump to its settings; undo/redo.
- Accessibility: every inspector control labelled; keyboard-operable sliders.
- Visual tone: a design tool, calm and precise.

### 2.4 Lists, pages and smart filters

- Per-page list/grid/size/sort/columns, extra info fields, overlays (favourite, offline).
- Smart filters as chips and saved smart playlists (rules on genre, year, rating, play count, added date, format).
- Done: filters evaluate locally in under 50 ms on 100k tracks; saved filters persist. Proof: benchmark + UI tests.

### 2.5 Sound per output device

- Profiles per output device (each PipeWire sink): ReplayGain mode, preamp, EQ, crossfade.
- Parametric EQ (reuse PATINA DSP designs), AutoEQ headphone profile import, preamp auto-clip guard.
- Fades on play/pause, crossfade, smart fades (skip crossfade on gapless albums).
- Done: switching headphones switches profile within 200 ms. Proof: loopback capture with two null sinks.

### 2.6 Lyrics and waveform

- Synced lyrics via OpenSubsonic `getLyricsBySongId`, plain lyrics fallback, LRC files in cache.
- Waveform computed in the background from cached audio, stored per track (PATINA analyser approach).
- Done: lyrics scroll in sync within 100 ms; waveform appears within 2 s of first play. Proof: tests + recording.

### 2.7 Offline and cache

- Pin albums/playlists for offline; cache size limit with LRU; offline mode shows only playable items.
- Done: with the network off, pinned items play and everything else is greyed. Proof: test with container stopped.

### 2.8 Continue from phone

- Read and write the play queue with `getPlayQueue`/`savePlayQueue` so the desktop picks up where
  Symfonium left off, and the reverse. Writes only when enabled.
- Done: queue saved on the phone appears on desktop start with position within 1 s. Proof: Trevor's manual
  check with his phone plus an automated container test.

---

## Phase 3: v0.3 Community

- Style gallery backed by a public GitHub repository of `patina-style` files (index JSON, screenshots,
  moderation by pull request). In-app browse, preview, install. No account system.
- Mixes (artist, album, decade, similar via `getSimilarSongs2`), Home sections editor.
- Multiple servers in one library view.
- Each item gets its own done condition and proof method before work starts.

---

## Test Plan

- Every PR: `just check` (fmt, clippy -D warnings, unit tests, `cargo deny`, `forbid(unsafe_code)` audit,
  front-end typecheck and tests).
- Nightly locally: integration tests against the Navidrome container, loopback audio tests, UI tests with
  screenshots in light/dark/black, 100k-track performance benchmarks with thresholds.
- Before each release: package install matrix (Fedora, Ubuntu, Debian), Trevor's daily-use check against
  his real server, and a fuzzing run of the style importer.

## Decisions (2026-11-24)

1. **Decoder:** use an existing safe decoder library (Symphonia) for playback. PATINA codecs are not required.
2. **Platforms:** Linux only.
3. **Real server writes:** off until Trevor enables them per server. Development uses the local Navidrome container.
4. **Design:** DESIGN.md + master.html approved by Trevor (2026-11-24). Integrated, themed title bar.
6. **Omarchy:** supported release target with an "Omarchy theme" colour source (Trevor, 2026-11-24). Trevor will get an Omarchy machine for the final hands-on check.
5. **Fresh-install colours:** follow the playing cover by default (now playing colour source = Material); verdigris seed when nothing is playing.

7. **Native UI: Slint** (Trevor, 2026-11-25), after the bake-off (`design/plans/2026-11-24-native-bakeoff.md`).
   Accepted with it: the shipped app becomes GPL-3.0-only (Slint's open-source licence), and
   Slint-generated code may contain `unsafe` inside one generated module only; all hand-written code
   keeps `forbid(unsafe_code)`. The Tauri app stays the daily driver until the native app reaches parity.

8. **Release target: Monday 2026-11-30** (Trevor, 2026-11-25), shipping the native Slint app. Priority is a polished native UI over further benchmark work.

## Open Decisions

- None blocking Phase 0.

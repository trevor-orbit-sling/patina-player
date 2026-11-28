# Patina Player: brand-applied UI guide

> This file says what Patina Player looks like as working software. It applies the ui-craft
> standards (S1 to S6) and records only this project's values, its assets, and where it departs
> from a standard (section 8, by rule ID). Read it before building or changing any UI, then build
> from the master UI page. If code and this file disagree, fix one of them in the same change.

Master UI page: `design/master.html` (open the file; no server, no network) · Sources: `design/src/` ·
Roadmap items covered: Phase 0 design guidance, 1.1, 1.3–1.8, 1.10, diagnostics · Last reviewed: 2026-11-24

**Status: direction picked by the agent, not yet confirmed.** Trevor's approval goes in section 9.

## 1. Thesis

### Brand discovery (S1.1)

There is no brand guide, logo, website or UI yet. `app/src` is an empty SvelteKit shell.

| Source | Found | Notes |
| --- | --- | --- |
| `roadmap.md` Principles 3, 4, 5 | Instant, near-native, theming is data | These are the brief |
| `roadmap.md` Phase 0 design guidance | "Calm, dense, album art first. Colour comes from the music, not from chrome." | Adopted as the thesis |
| Symfonium on Trevor's phone (local research, not in the repo) | Material 3 dynamic colour end to end. Chip rows for settings. 8 px-ish corners, not pills. Play button bottom-left on a cover. Waveform progress. | Structure and controls mirrored. No assets or theme files copied |
| PATINA family name | Patina is the green film on aged copper | Default seed is verdigris `#3E9E8F`. Proposed, needs approval |
| Desktop | Fedora 45, GNOME (Adwaita Sans) first, KDE (Noto Sans, Breeze) second | System font, integrated themed title bar |
| Voice | None yet | Proposed in section 5 |

### Direction (S1.2)

- **In one sentence:** a quiet, dense desktop tool where the covers are the only loud thing and the
  whole window takes its colour from them.
- **Direction:** Precision tool (ui-craft shelf no. 2: uniform small radius, 32 px rows, 100 to 200 ms
  motion), carrying Material 3 colour roles instead of a brand ramp. Shortlist was Precision tool,
  Instrument (too much HUD for a library browser) and Bold consumer (Symfonium's own phone feel: too
  large and round for a mouse-and-keyboard window).
- **Feels like:** GNOME Music's calm, foobar2000's density, Symfonium's colour.
- **Must never feel like:** a website in a frame, a Spotify clone, or a Material phone app stretched
  to 1440 px.

## 2. Tokens

All tokens live in `design/src/tokens.css`. It is the only file that may contain a colour literal.

### The theming contract

| Group | Who writes it | What |
| --- | --- | --- |
| `--md-sys-color-*` (37 roles) | Rust colour engine | Material 3 roles as sRGB hex, written on `:root` in one frame |
| `--pp-shape-scale`, `--pp-font-ui` | Style document | Corner radius multiplier (0 to 2) and font |
| Everything else `--pp-*` | This guide | Fixed scales, or `color-mix()` of the roles above |

Rules:

1. Components read tokens only. No hex, `rgb()` or named colour in any component, Svelte file or
   inline style. `[check]` ai-look-scan "Raw colour values".
2. The engine emits exactly these roles: `background`, `on-background`, `surface`, `surface-dim`,
   `surface-bright`, `surface-container-lowest`, `-low`, `surface-container`, `-high`, `-highest`,
   `surface-variant`, `surface-tint`, `on-surface`, `on-surface-variant`, `inverse-surface`,
   `inverse-on-surface`, `inverse-primary`, `outline`, `outline-variant`, `primary`, `on-primary`,
   `primary-container`, `on-primary-container`, the same four for `secondary` and `tertiary`,
   `error`, `on-error`, `error-container`, `on-error-container`, `shadow`, `scrim`.
   The `fixed` roles are not used by the UI.
3. Modes are data, not CSS branches. `data-pp-mode="light|dark|black"` on `:root` only sets
   `color-scheme` for native scrollbars. Black is the dark scheme with `background`, `surface`,
   `surface-dim` and `surface-container-lowest` set to pure black; panels keep their dark tones.
4. A scheme change swaps the whole set at once. Never half a set.
5. Hover, pressed, disabled, focus, scrim and shadows are derived in the token file with
   `color-mix()` from roles (`--pp-state-hover` is `on-surface` at 8%, pressed 14%). The engine
   does not emit state colours.
6. Cover art is content, not chrome. It is the only colour that does not come from a token.
7. The registered-property cross-fade (`CSS.registerProperty` with `<color>`, then a `transition`
   on `:root`) is the proposed mechanism for Spike B. Needs measuring in WebKitGTK.

Role use:

| Role | Used for |
| --- | --- |
| `surface` | Browser area, window background |
| `surface-container-low` | Sidebar, queue panel, settings groups |
| `surface-container` | Transport bar |
| `surface-container-high` | Buttons at rest, fields, menus, Jump |
| `surface-container-highest` | Button hover, key caps, skeletons |
| `on-surface` / `on-surface-variant` | Text / secondary text and icons |
| `outline` / `outline-variant` | Chip outline / hairlines and dividers |
| `primary` / `on-primary` | The one accent: play button, primary button, progress, focus ring, current track |
| `secondary-container` / `on-secondary-container` | Selected and current: nav item, table rows, chips, Jump row, menu row |
| `tertiary-container` | Info banner only |
| `error*` | Errors and destructive buttons only |
| `inverse-*` | Toasts and tooltips |

Contrast, measured over every sample scheme (5 seeds, 9 palette styles, 3 modes) by
`design/tools/check.py`. Worst case at Default contrast and above:

| Pair | Worst ratio | Needs |
| --- | --- | --- |
| `on-surface` on `surface` | 14.3 | 4.5 |
| `on-surface` on `surface-container-highest` | 9.3 | 4.5 |
| `on-surface-variant` on `surface-container-high` | 7.6 | 4.5 |
| `on-primary` on `primary` | 6.4 | 4.5 |
| `on-secondary-container` on `secondary-container` | 4.5 | 4.5 |
| `on-error-container` on `error-container` | 5.2 | 4.5 |
| `primary` on `surface` (icons, focus ring) | 6.1 | 3 |
| `outline` on `surface` (chip outline) | 4.2 | 3 |

At Low and Very low contrast, secondary text drops to 3.5 and chip outlines to 2.0. That is the
user's choice; Settings shows the failing rows in its contrast check (roadmap 1.7).

### Type

System font by default: `system-ui`, then Adwaita Sans, Cantarell, Noto Sans, Noto Sans CJK.
Sizes are in rem so the desktop text-scale setting applies.

| Role | Size / line | Weight | Notes |
| --- | --- | --- | --- |
| Now Playing title | 28 / 1.18 | 700 | Tracking -0.015em, up to 3 lines, balanced |
| Page title | 20 / 1.25 | 650 | |
| Shelf and panel title | 16 / 1.25 | 650 | |
| Body, row title, buttons | 14 / 1.43 | 400, 550, 650 | |
| Secondary text | 13 | 400 | `on-surface-variant` |
| Labels, times, counts, key caps | 12 | 400 or 650 | Never smaller. No uppercase tracking |
| Numbers | | | `tabular-nums` everywhere |

### Shape, space, depth, motion

- **Radius:** xs 4 (thumbs, key caps, menu rows), s 6 (buttons, chips, rows, fields), m 8 (album
  tiles, menus), l 12 (Jump, settings groups, big cover), full (play button, switch, slider thumb).
  All multiply by `--pp-shape-scale`. Nested corners are concentric.
- **Spacing:** 4, 8, 12, 16, 24, 32, 48.
- **Density:** rows 32 px, two-line rows 48 px, controls 32 px, transport buttons 40 px,
  native top bar 40 px, transport bar 72 px, sidebar 232 px, queue 320 px.
- **Elevation:** tone steps separate fixed panels. No borders between panels. Shadows only on
  things that float: menus, Jump, toasts, the dragged row, the Now Playing cover.
- **Motion:** press 120 ms to scale 0.97. Menu, tooltip, toast 150 ms fade. Queue panel 220 ms
  slide when opened by pointer. Colour change 320 ms cross-fade of colour only. Jump, keyboard
  navigation, row highlight and anything started from the keyboard: no animation. Under reduced
  motion, colour changes are instant.

### Assets (S1.8)

| Asset | Choice | Licence | Rules |
| --- | --- | --- | --- |
| Icons | Lucide 1.8.0, as an inline SVG sprite built by `design/tools/gen_icons.py` | ISC | 16 px beside text, 20 and 26 px in transport. Stroke 2. Play, pause, skip and "on" hearts are filled. Never mix sets |
| Fonts | The system font. Nothing bundled | n/a | A user-chosen font is a style-document setting |
| Imagery | The user's cover art | n/a | Missing cover is a designed tile (disc icon on `surface-container-highest`). The gradient tiles on the master page are stand-ins |

## 3. Layout and surfaces

- **Window:** integrated title bar (merged with the header bar), then three columns (sidebar, browser, queue), then the transport bar
  across the full width.
- **Title bar (decided by Trevor 2026-11-24):** our own, integrated with the header bar and themed
  from the same tokens, like GNOME's own apps. Window decorations off in Tauri; the header bar is the
  drag region (double-click maximises, right-click opens native top bar preferences, which include the window menu) and carries minimise,
  maximise and close buttons placed per the desktop's button layout setting. Resize edges and
  keyboard window shortcuts must keep working. The master page's "Integrated" sketch becomes the spec.
- **Native top bar (40 px):** The sidebar, browser and queue surfaces continue up to the window edge. A surface tint fades in as the active page scrolls. Home and For You shelves scroll beneath the bar. Back/Forward, full Jump and Queue are visible by default. Right-click or Settings → Appearance → Top bar opens the order, visibility and Jump style controls. These choices apply to the library.
- **Sidebar:** server switcher at the top, Home, For You, Library, Playlists, then Settings and sync status
  at the bottom. Order never changes.
- **Queue:** docked from 1200 px window width, including in native Now Playing so it leaves the
  waveform and playback controls reachable. Below that it slides over the current view from the
  right. Click the view outside the queue or press Escape to close the overlay.
- **Transport:** cover and title, controls, waveform with times, tools. Below 1100 px shuffle,
  repeat, lyrics, output and the volume slider fold away. Minimum window is 900 x 600.
- Native **Now Playing** opens in Lyrics left by default. Large lyrics sit left of the cover
  and playback controls. Over colour centres the lyrics on the blurred cover and
  uses a horizontal player below. Under cover keeps the large cover beside the title, lyrics and
  waveform. The floating lyrics cog and Settings > Now Playing select the arrangement. Each shows the full list and a clickable Next up beside the player.
  All three use darkened, blurred album art. New art fades in over 320 ms. While playing, a 45-second drift slowly zooms the art. Pause freezes it. Reduced motion or turning off Moving background keeps it still.
- The **balanced cover view** opens when the listener hides lyrics. While lyrics are enabled, loading and empty states stay in the lyrics column. The
  cover and the info column form one centred group,
  48 px apart, centred in the window. The cover's edge is the smaller of the free height and 46% of the
  window's width; the info column is as tall as the cover and 360 to 640 px wide, with the track at the
  cover's top edge, the waveform and controls in the middle, and Next up at its bottom edge. No panel
  behind the cover; a cover that is not square keeps its shape in the square slot. The native top bar shares the blurred backdrop. Only Collapse, Queue and the desktop window buttons remain, fading after three seconds of inactivity. Pointer movement and keyboard focus reveal them. Hover and open popovers keep them visible. Below 1100 px the cover goes above the info, still one
  centred column. All of it over a blurred copy of the cover under a 78% surface veil; a solid surface
  is the alternative (`data-bg="solid"`).
- **Cards:** only for settings groups (the GNOME boxed-list look). Everything else is rows, grids
  and tone steps.

## 4. Components as applied

Each is on the master page with its states pinned (`#components`) and in use in a window.

| Component | Look here | Anchor | Most likely mistake here |
| --- | --- | --- | --- |
| Button | 32 px, radius s. Primary is `primary`; tonal is `secondary-container`; default is `surface-container-high`; quiet is bare | `#components` | Two primary buttons on one page |
| Icon button, play | 32 px square; transport 40 px round; play is a filled `primary` circle. A toggle that is on turns primary and gains a dot | `#components` | Colour as the only "on" cue |
| Chip | 32 px, radius s, 1 px `outline`. On: filled `secondary-container` plus a check | `#settings` | Pills. Symfonium's chips are rounded rectangles |
| Album tile | Cover radius m, title 14/600, artist 13. Play button appears bottom-left on hover and focus | `#albums` | Making the hover play button the only way to play. Double-click, Enter and the menu also play |
| Track table | ARIA grid, 32 px rows, 24 px cover thumb, sticky header, sort arrow on the sorted column only. The playing title uses primary at the usual title weight. Three small equaliser bars replace the number, moving gently during playback and staying still when paused or under reduced motion. The resting row keeps the ordinary row background. Keyboard focus and explicit multi-selection use a faint neutral fill. A plain pointer click leaves no selection fill | `#tracks` | Zebra stripes, or row actions that only show on hover |
| Menu | Radius m, 32 px rows, shortcut on the right, opens at the pointer | `#tracks` | Letting the browser's own menu show |
| Jump | 640 px wide, 52 px input, grouped rows with art, key hints on the highlighted row and in the footer | `#jump` | Moving real focus into the rows, or animating it |
| Waveform | 2 px bars, 2 px gaps, played part `primary`. It is a slider | `#transport` | A spinner while it loads. Use the plain bar |
| Settings row | Icon, label, help, then a chip row or a switch. Groups have "Restore defaults" | `#settings` | Hiding options in dropdowns. Symfonium shows every option |
| Onboarding | Centred 560 px card. Start with “Connect a server” as the primary action and “Play music from a folder” as the secondary action. The server flow keeps its step indicator. The folder flow shows scan progress and opens the same library. Field errors stay next to the relevant input. | `#onboarding` | Leaving the keyboard on the button from the previous step |
| Music folders | Settings → Library uses the same card as General. Show home-relative paths with a bold folder name. A completed scan shows its relative age and track count. During a scan, show progress and put Cancel beside the folder. Put the quiet path link beneath Add folder. | `app-native/ui/pages/library_settings.slint` | Giving local folders a separate library interface |
| General and Playback rows | Single column up to 640 px. Put a switch, select or slider next to its label and help. Keep status messages aligned with the row text. | `#general-settings` | Separating controls from the help that describes their effect |
| Saved server row | Show the active server as "In use". Keep connection actions on the right and the server facts beneath the identity. Truncated names and addresses carry their full text in `title`. | `#servers` | Omitting the active marker or making the full address inaccessible |
| Server write permissions | Separate group under each server. Every switch starts off and links to its own label and help. "Not sent yet" identifies preferences saved for later versions. | `#servers` | Making one server's permission look like an app-wide setting |
| Sidebar server block | A button as wide as its name: state dot, name, chevron. Named after the server's host (`music.example.net`) unless the user names it. Click opens a 288 px popover (menu surface): Rename in place, Switch server when several are saved, Server settings. The dot is the sync state by shape and colour (solid synced, pulsing ring syncing, diamond error, grey ring offline). A tooltip on hover (600 ms) or keyboard focus (at once) gives name, user, state with an icon, and last synced. The sidebar footer shows a sync line only while syncing or after a failure | `#server-block` | Showing the URL as the name, a permanent "Synced" line, or colour as the only state cue |
| About & diagnostics | Settings tab "About". Report actions first (Copy diagnostics is the page's one primary button, Export a debug bundle asks for a path inline), then facts, a memory table with a total, the last 200 log lines in a mono box that scrolls inside itself, and the developer overlay switch. Nothing shown or copied is a credential; log lines are redacted again in the UI | `#diagnostics` | Summarising an error instead of showing its real text, or letting the log widen the page |
| Developer overlay | Ctrl+Shift+D. 320 px, top right under the header bar, `inverse-surface`, mono tabular numbers. Never animates, never takes focus. Development builds always; release builds behind the About switch | `#diagnostics` | Measuring while hidden, or covering the window buttons |
| Segmented control | Radiogroup of equal-width segments on `surface-container-highest`, one `surface` thumb that slides 150 ms for a pointer and jumps for the keyboard. 28 px, or 44 px with a second line. A whole row can be off (`aria-disabled`, no tab stop) | `app/src/lib/components/Segmented.svelte` (not on the master page yet) | More than five segments, or using it for actions |
| Stream quality chip | Names the stream, never the setting: "FLAC 16/44.1", "FLAC · Lossless", "MP3 320", "Opus 192" plus a small convert glyph, "…" while unknown. 24 px face with a 1 px outline inside a 32 px target. Read from the decoder; the file's tags until then | `QualityControl.svelte` (not on the master page yet) | Showing "Original", or saying "Lossless" of a lossy codec |
| Stream quality popover | 360 px, radius l, floats. Two radios: Original (the file's facts and data per hour) and Convert on the server, with a Format row and a Bitrate row of segments under it, off while Original is chosen. A format the server did not really send when asked is off with the reason beneath. "This song now" or "From the next song" (the default) appears when the playing song still has the old stream. Saves as it changes. The same body is the per-server default in Settings > Playback | `QualityPanel.svelte` (not on the master page yet) | A native select, or offering a format the server cannot make |
| Native lyrics | The full list measures each wrapped line across the column. The active cue is larger and bold. Scroll to pause following, then choose Back to current line to resume. The list is one tab stop. Up/Down moves, Enter seeks and clicking a synced cue seeks. Hover or focus the lyrics to reveal the cog for layout, half-second offset and Hide lyrics. L toggles lyrics in Now Playing | `app-native/ui/pages/lyrics.slint`, [Now Playing v2](mockups/now-playing-v2.html) | Covering playback targets or animating keyboard seeks |
| Web transport lyrics | Panel in the compact transport. In the web Now Playing screen, Split shrinks the cover and puts lyrics below. Immersive places the lyrics on a blurred cover with a token scrim and puts transport in one row below. Hand scrolling pauses follow for 5 s. L toggles lyrics | `Lyrics.svelte`, `NowPlaying.svelte` | Low contrast on the scrim |
| Artist and album info popover | Opened by clicking the album or artist name in Now Playing, hung from that name. 400 px, at most 70% of the window's height, scrolls inside, radius l, floats. 72 px picture (round for an artist), name, local facts; actions at once (the one primary is Open artist / Open album); then the server's biography or notes clamped to three lines with Read more, similar artists as chips, and links that open in the system browser marked with an arrow. Skeleton while the text is fetched; "No biography on the server"; a fetch error with Try again that leaves the actions working. Focus goes to the first action and back to the name | `InfoPopover.svelte` (not on the master page yet) | Loading remote images in the webview, or blocking the actions on the biography |
| Play on | Cast glyph in the transport and labelled button in Now Playing. The glyph uses the accent while a remote output owns playback. Now Playing names the output in the button. The 368 px popover lists This computer first, then devices with a type icon, a friendly name, and a muted protocol and state line. A check marks the current output. Stop casting is visible while connected in the popover, Now Playing, and Casting settings. It returns to local playback paused. Pending and failed connections show their state on the affected row. Settings enables the experimental Music Assistant source, which starts off. Its source-approval row has a Cancel action. Casting settings opens the shared controls for TV screen, remembered outputs, Sendspin pairing and Snapcast. For servers using HTTP, the TV screen group says Google standard will be used and keeps the preferred screen for HTTPS servers. For Music Assistant, pair under Players and select Sendspin Source (Patina Player) in Browse on the destination speaker or group. Tab reaches the receivers, and Esc closes the picker and restores focus. | `app-native/ui/pages/play_on.slint` and the Play on specimen | Raw discovery IDs, or relying on colour alone to mark the active receiver |
| Spectrum | A band of 56 bars in the Now Playing control column, above "Next up" in the balanced view. Bars are 2.5 px apart with radius xs on top, `primary` when loud and leaning to `primary-container` when quiet. It is a visual aid and hidden from assistive technology. Frames are requested while it is visible. Settings > Now Playing controls it in native, and reduced motion turns it off. Web Immersive hides the spectrum | `Spectrum.svelte`, `app-native/ui/pages/spectrum.slint` | Per-bar DOM nodes, or drawing while paused or hidden |
| Toast, banner, empty | Toast on `inverse-surface` with Undo. Banner on `error-container` with a retry | `#components` | "Something went wrong" |

On Omarchy installations, Appearance shows a “Match Omarchy theme” switch above the colour choices.
It follows changes to the active theme, and disables the colour source, seed, palette, contrast and
now playing colour controls while on. The theme mode still applies. The switch is hidden elsewhere.

## 5. Words in the UI

- Plain and specific. British spelling. No exclamation marks.
- Buttons are verbs that name the result: "Shuffle all", "Play next", "Add to queue", "Try again".
- Errors say what happened, what still works, and what to do: "Can't reach Home server. Your
  library is still here; streaming is paused."
- Empty states say what will appear and how: "This playlist is empty. Drag tracks here, or
  right-click a track and choose Add to playlist."
- Counts use thousands separators. Times are `m:ss`.

## 6. Signature moments

- **The colour follows the music.** When the track changes, the whole window cross-fades to the
  new cover's scheme. This is the one loud thing.
- **The waveform.** The only decorative shape in the chrome, and it is also the seek control.

## 7. Never

- No colour literal outside `tokens.css`. Theming is data. `[check]`
- No text selection on chrome, no pointer-hand cursor on buttons, no rubber-band scroll, no
  browser context menu. They are web tells. Track, album and artist names in Now Playing are
  selectable on purpose.
- No control that exists only on hover. Touchpads and keyboards cannot find it.
- No animation on Jump or on anything started from the keyboard.
- No pills for chips or buttons, and no radius outside the scale. `[check]`
- No remote fonts, remote images or scripts. Strict CSP. Fonts are bundled locally (see §9). `[check]`
- No borders between panels. Tone steps do that job.
- No second accent. `tertiary` is for the info banner only.
- No uppercase tracked labels, gradient text, glow or glass. Exception (Trevor, 2026-11-26): the floating lyrics cog and quick menu in Now Playing are translucent glass over the blurred art.

## 8. Deviations from the standards

| Rule | What this project does instead | Why |
| --- | --- | --- |
| S1.3.2 two token tiers | Components read `--md-sys-color-*` directly | Material roles are already semantic, and they are the import and export format |
| S1.4.1, S1.4.3, S1.4.6 OKLCH ramps | The engine works in HCT and emits sRGB hex | Parity with material-color-utilities is a roadmap requirement |
| S1.4.4 no pure black | Black mode is pure black | It is a named Symfonium mode |
| S1.5.8 interactive text 14 px | Chips and segmented options are 13 px | Dense desktop tool, pointer and keyboard only |
| S1.6.5 controls 40 to 44 px | Controls are 32 px | Matches GNOME and KDE control height. Targets stay above the 24 px floor (S5.1.10) |
| S4.2.1 focus ring 3 px | 2 px ring, 2 px offset, in `primary` | Matches the desktop's own focus ring |
| Theming contract rule 1 (components read roles as the engine wrote them) | Inside Immersive lyrics, `.pp-on-scrim` (in `app.css`) points `on-surface`, `primary`, `outline` and the container roles at inks that work on the dark lyrics scrim in every mode (`--pp-on-scrim`, `--pp-primary-on-scrim` in the token file, chosen with `light-dark()`) | The scrim is dark in light mode too, so the light scheme's own inks would fail contrast there. Only tokens are used; nothing is a literal |
| S6.5.1 phone checks | Not run | Linux desktop only. S5.4 used instead |
| S2.4 URL state | Master page keeps scheme state in the URL. The app has no URL bar | Tauri app; view state persists through Rust settings |

## 9. Decisions log

- 2026-11-24 Direction, default seed and every value above were picked by the agent. Awaiting
  Trevor's approval.
- 2026-11-24 Jump opens with no animation. Roadmap 1.4 says "a short fade"; ui-craft S3.29.4 says
  none for something opened all day. Flagged for Trevor.

- 2026-11-24 Queue slide-over (app differs from the master page). Below 1200 px the master page's
  slide-over covers the header bar's right end, which in the real window holds the Queue toggle and
  the window buttons, so an open queue could not be closed and the window could not be closed from
  its buttons. In the app the slide-over carries its own "Hide queue" button and the right-hand
  window buttons, takes focus when it opens, returns it to the Queue button, and closes on Esc or a
  click outside. The window buttons sit in the queue's head whenever the queue is showing. The
  master page still shows the old sketch and needs the same change.

- 2026-11-24 Server naming (Trevor). The top-left showed the raw URL. A server is now named after
  its host unless the user names it, existing names equal to the URL are migrated once, and the name
  is renamed in place from the sidebar.
- 2026-11-24 Sidebar sync line (Trevor). "Synced 24 Nov 2026, 7:55 pm" under Settings wasted space.
  That information now lives in the server block's tooltip; the footer speaks only while syncing or
  after a failed sync. Do not bring back a permanent status line.
- 2026-11-24 The About tab is labelled "About", not "About & diagnostics": seven tabs must fit on
  one line with the queue docked at 1280 px. Flagged for Trevor.

- **2026-11-24 — Bundled fonts allowed.** Trevor asked for popular Google Fonts. 20 OFL/Apache
  fonts ship in the app and load only when chosen; system font stays the default. Remote fonts
  remain banned.
- **2026-11-24 — Immersive lyrics over a blurred cover.** A background treatment of the cover in
  Now Playing, with a token scrim for 4.5:1. Glass on chrome stays banned.
- **2026-11-24 — Quality chip names the stream** ("FLAC 16/44.1", "Opus 192"), not the setting
  ("Original"). Plan: `design/plans/2026-11-24-quality-and-lyrics.md`.

## 10. Where it lives in code

| Thing | Path |
| --- | --- |
| Tokens | `design/src/tokens.css` (move to `app/src/lib/theme/tokens.css` in Phase 1) |
| Component CSS | `design/src/app.css` |
| Shared onboarding and settings CSS | `design/src/onboarding-settings.css`, imported by the app and inlined in the master |
| Master UI page | `design/master.html`, built by `python3 design/build.py` from `design/src/` |
| Icon sprite | `design/src/icons.svg`, built by `design/tools/gen_icons.py` |
| Sample schemes | `design/src/schemes.json`, built by `design/tools/gen_schemes.py`. A design fixture, not the engine |
| Proof | `design/proof/`, `design/tools/shoot.py`, `design/tools/check.py` |

## Proof (S6), 2026-11-24

| # | Check | Proves | Result | Evidence |
| --- | --- | --- | --- | --- |
| 1 | States | S6.2 | partial | Pinned on the master page: hover, pressed, focus, busy, disabled, selected, current, dragging, missing cover, loading tile, loading waveform, error banner, sync progress, empty, no match. Not built: no-permission, offline per page |
| 2 | Worst-case data | S6.3 | pass | A 116-character album title, a 190-character track title, CJK artists, albums and playlists, a three-name artist. All truncate with a tooltip. `break-ui` itself not run |
| 3 | Keyboard, focus, overlays | S6.4 | pass | `tools/check.py`: 37 scripted checks. Jump, menu, chip rows, table rows, waveform slider, focus return |
| 4 | Behaviour specs | S6.4.4 | partial | Jump follows `specs/command-menu.md`. The menu has no submenu or safe triangle yet. The toast is a single simple one, not the stacked spec |
| 5 | Desktop | S5.4 | pass | 1440x900, 1000x700, and no sideways scroll at 900x600. Tested in Chromium only. **WebKitGTK not tested** |
| 6 | Look | S6.6 | pass | ai-look-scan: no tells. Contrast table above. axe: no violations in light, dark and black |
| 7 | Browser proof | S6.7 | pass | 56 screenshots viewed. No console errors, no network requests. `shoot.py --desktop` clean, also with `--dark --reduced-motion` |
| 8 | Fresh review | S6.8 | n/a | One agent did the work |
| 9 | Taste captured | S6.9 | n/a | No corrections yet |

Known gaps: WebKitGTK rendering (`color-mix`, `@property` transitions, `popover`, container
queries, SVG `mask`) is unproven until the app shell runs this page. Colour spec 2025, the colour picker and "Custom theme" are shown but not live on the page.
The mapping of the five now-playing colour sources to engine calls is a guess.

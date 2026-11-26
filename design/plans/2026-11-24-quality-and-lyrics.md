# UI plan: stream quality picker and Now Playing lyrics layouts

Status: approved by Trevor in conversation (2026-11-24); implementation in progress on `work/np2`.
Mode: ui-craft **Build**. Governs: transport bar quality chip, quality popover, Settings > Playback
per-server default, Now Playing lyrics layouts. Builds from `design/DESIGN.md` and `design/master.html`;
every new piece is added to the master page in all its states first (ui-craft step 2).

## Why

Trevor, using the app daily on his real Navidrome:

- "I don't love the audio quality selector. It should pop open bigger, with a selector."
- "It says 'Original' rather than 'FLAC 16-bit' or 'Lossless'."
- "Is that selection just what Navidrome offers?"
- "In Now Playing, when I show lyrics, either shrink the album art or show synced lyrics over the
  blurred album art."

## User stories

- As a listener, I can see at a glance exactly what is playing (format, bit depth, sample rate, or
  the transcode), so I trust the sound.
- As a listener on a slow connection, I can pick a smaller stream in two clicks and know what it
  costs in data, without leaving the song.
- As a listener reading along, I can choose lyrics beside a smaller cover, or big lyrics over the
  blurred cover, and the app remembers my choice.

## 1. Quality chip (transport bar and Now Playing)

Layout: a compact chip right of the time readout in the transport bar, and under the track meta in
Now Playing. Button with text, 24 px tall in the transport (S5.1.10 dense desktop: 32 px hit area
via padding), radius s (DESIGN.md §2, no pills).

Words (S2): the chip names the stream, not the setting.

| Playing | Chip text | Accessible name |
| --- | --- | --- |
| Original lossless, bit depth known | `FLAC 16/44.1` | "Stream quality: FLAC, 16-bit, 44.1 kHz, lossless. Change" |
| Original lossless, bit depth unknown | `FLAC · Lossless` | same pattern |
| Original lossy | `MP3 320` | "Stream quality: MP3, 320 kbps, original file. Change" |
| Transcoded | `Opus 192` + small convert glyph | "…converted by the server from FLAC. Change" |
| Not known yet | `…` (busy) | "Stream quality: checking" |

Source of truth: decoder stream info (codec, bit depth, sample rate, measured bitrate), falling back
to Subsonic song fields `suffix`, `bitDepth`, `samplingRate`, `bitRate`. "Lossless" is never shown
for a lossy codec.

## 2. Quality popover

Component: S3.26 Popover, hand-built to `specs/dialog-and-popover.md` (Popover API `popover="auto"`,
JS placement with flip/shift 5 px, `aria-expanded` on the chip, top layer per S4.3.4). It holds a
form, so focus moves to the selected option on open and returns to the chip on close (S3.26.3).
Width 360 px. Radius l, shadow (it floats: DESIGN.md elevation).

```
┌ Stream quality ───────────────────────────────┐
│ ● Original                                    │
│   FLAC · 16-bit · 44.1 kHz · ~900 kbps        │
│   Lossless · about 400 MB per hour            │
│ ─────────────────────────────────────────────│
│ ○ Convert on the server                       │
│   [ Opus · recommended ][  MP3  ][  AAC  ]    │  S3.14 segmented, radiogroup
│   96 · 128 · 192 · 256 · 320 kbps             │  S3.14 segmented (5 stops)
│   about 86 MB per hour                        │
│   AAC isn't set up on this server.            │  disabled-with-reason (S3)
│ ─────────────────────────────────────────────│
│ Apply  ( This song now )( From the next song )│
│                         [ Server default… ]   │  link to Settings > Playback
└───────────────────────────────────────────────┘
```

- Two radios at the top (S3.6): Original vs Convert. The format and bitrate rows are segmented
  controls (S3.14.1/.2: native radios in fieldsets, arrow keys, equal widths, one thumb sliding with
  `transform`). Format/bitrate rows are disabled while Original is chosen.
- Availability, answering "is that what Navidrome offers?": formats come from the OpenSubsonic
  `transcoding` extension when the server advertises it; otherwise probe once per server (tiny
  stream request per format), cache the answer, and show unavailable formats disabled with the
  reason. Bitrate stops are Patina's list; the server caps to them. Say so in a one-line footnote.
- "This song now" restarts the current track in the new quality at the same position (busy state
  on the button while it re-buffers). "From the next song" saves only. Default: From the next song.
- Data estimate: bitrate × 3600 / 8, rounded; for Original use the measured or tagged bitrate.
- States (S3 rule: every state): loading (probe in flight: rows skeleton, chip busy), error (probe
  failed: formats shown, note "Couldn't check which formats this server supports"), disabled
  options with reasons, applying (busy), applied.
- Settings > Playback reuses the same panel body inline as the per-server default (no popover).

Motion: chip-triggered open 150 ms (`--pp-dur-pop`) ease-out from `scale(0.97)` + opacity, origin
at the chip (S3.26.2, S4.6.6). Keyboard-opened (Enter/Space on focused chip): no animation
(S4.6.2, DESIGN.md Never). Reduced motion: opacity only (S4.6.10). Thumb slide 150 ms.

## 3. Now Playing lyrics layouts

Toggle: the lyrics button in Now Playing and the transport; `L` toggles lyrics anywhere (not in
text fields). A two-option segmented control in the lyrics header picks the layout: **Split** |
**Immersive**. Remembered per user (prefs), default Split.

### Split

```
┌───────────────────────────────────────────────────────────┐
│ [cover 280]   Song title                                  │
│               Artist · Album                              │
│               waveform ─────────●──────────               │
│                                                           │
│   previous line (60% opacity)                             │
│   CURRENT LINE (on-surface, 28/36, weight 600)            │
│   next line                                               │
│   …                                                       │
└───────────────────────────────────────────────────────────┘
```

Cover shrinks from its full size to 280 px and moves to the top-left; meta and waveform sit beside
it; lyrics fill the remaining area. Motion when opened by pointer: 220 ms (`--pp-dur-panel`)
ease-in-out, `transform` only (FLIP the cover, S4.6.7); opened by `L`: instant (S4.6.2).
Reduced motion: cross-fade only.

### Immersive

Full-window lyrics over the current cover, scaled to cover the window, `filter: blur(48px)`,
saturate 1.2, darkened with a scrim from tokens (`--md-sys-color-scrim` at the opacity needed for
4.5:1, S5.1.2). Type 32/44 current line, 24/36 others; other lines at 55% opacity, still meeting
4.5:1 against the scrimmed background in light, dark and black (measure on the five sample covers in
the master page, record the numbers). Small cover thumb + title bottom-left, transport stays.
This is a background treatment of the cover, not glass on chrome: DESIGN.md "Never: glass" stays
true for panels; record this as a §9 decision.

### Both layouts

- Current line: highlighted within 50 ms of its cue; auto-scroll keeps it at 40% of the viewport
  height; manual scroll pauses auto-scroll and shows "Back to current line" (button), resuming after
  5 s idle or on click.
- Click a line to seek (pointer); Up/Down move a line cursor, Enter seeks (keyboard, no animation).
- Offset nudge −0.5 / +0.5 s with the current offset shown, remembered per track.
- Plain (unsynced) lyrics: static, scrollable, no highlight, small "Not synced" note.
- No lyrics: empty state "No lyrics for this song" + the source checked (server, embedded tags).
- Loading: three skeleton lines. Error: "Couldn't load lyrics" + Retry.
- Auto-scroll is motion that runs on its own: the pause behaviour above satisfies S4.6.11.

## 4. Live spectrum in Now Playing (added 2026-11-24)

Trevor: "use the big Now Playing space more efficiently: a frequency bouncing thing at the bottom,
on the level of the album art."

Layout (landscape Now Playing, no lyrics): a spectrum band along the bottom of the info column,
its baseline aligned with the bottom edge of the cover, height 25-30% of the cover, full column
width. In Split lyrics it sits under the shrunk cover's row; in Immersive it is hidden (lyrics own
the space). Bars rounded to radius xs, 2-3 px gap, coloured from `--md-sys-color-primary` with
quieter bands toward `--md-sys-color-primary-container`; no gradient text, no glow (DESIGN.md §7).

Data: real-time, post-DSP output (what you hear, after EQ and ReplayGain), not the file.
48-64 log-spaced bands, 30-4 kHz… 16 kHz, dB scale with -60 dB floor, fast attack (~15 ms) and
slower release (~200 ms) so it reads as music, not noise. 60 updates/s while visible; zero work
when Now Playing is closed, the window is hidden or minimised, or playback is paused (bars fall to
the floor and stop).

Motion and access: this is decorative motion that runs on its own, so it needs a pause control
(S4.6.11): a small toggle in the Now Playing "more" menu and Settings > Appearance ("Spectrum:
On / Off", default On). Under reduced motion it is off by default (S4.6.10) and the toggle says
why. `aria-hidden` (the waveform is the accessible progress control). Draw on one `<canvas>`
(no per-bar DOM), at device pixel ratio, sized by ResizeObserver; budget under 1 ms per frame.

Proof: captured frames at a sine sweep show the peak moving through bands in order; CPU of app +
WebKit with spectrum on vs off (load < 8); no frames drawn while hidden/paused (counter);
screenshots in light, dark and black with two covers; reduced-motion run.

## 5. Now Playing balance (added 2026-11-24)

Trevor: "it's unbalanced" (screenshot at 1744×921: cover 860 px inside a wider rounded panel, info
column ~520 px floating mid-height with empty space above, below and to its right).

Fix (S2 layout, DESIGN.md §3):
- One centred composition: cover + info column as a group, centred horizontally in the window,
  with a 48 px gap. Cover edge = min(available height, 46% of the window width); the info column
  is the same height as the cover and between 0.8× and 1× the cover's width (min 360, max 640).
- No panel behind the cover: the cover is the object (radius l, the one floating shadow). Covers
  that are not square keep their ratio inside the square slot, centred, no card.
- Vertical rhythm inside the info column, filling the cover height: top-aligned with the cover's
  top edge: title, album, artist, quality chip; middle: waveform with times, transport, volume row;
  bottom-aligned with the cover's bottom edge: the spectrum band (section 4), then "Next up".
  Nothing floats mid-height with empty bands.
- The context line ("Track 2 of 4 in the queue") aligns to the composition, not the window.
- Narrow windows (< 1100 px): cover above, info below, still one centred column, spectrum under the
  waveform.
- Proof: screenshots at 1000×700, 1440×900, 1744×921 (Trevor's size) and 2560×1080 (his ultrawide
  at 3440×1440 scale), light/dark/black, square and non-square covers; measure equal outer margins
  left/right of the group (±8 px).

## 6. Waveform optional (added 2026-11-24)

Trevor: "we should have waveforms optional." Settings > Appearance > Progress bar style (Symfonium
has the same setting): **Waveform** | **Bar**, chosen separately for the transport bar and Now
Playing (segmented, S3.14), default Waveform for both. Bar = a plain slider track 4 px tall with the
played part in `primary`, same seek behaviour and keyboard model as the waveform (it is the same
slider, only the drawing changes). When both are Bar, the backend skips waveform analysis entirely
(no CPU, no cache files); turning one back on analyses the current track on demand. Live switch,
no restart.

## 7. Artist and album info popovers in Now Playing (added 2026-11-24)

Trevor: "in Now Playing, if the user clicks the album link or artist name, pop something up." Also:
artist bios and album info from online sources.

Data (server first, no new network from the app): Subsonic/OpenSubsonic `getArtistInfo2`
(biography, images, similar artists, Last.fm/MusicBrainz links), `getAlbumInfo2` (notes, MBID,
links), `getTopSongs`, `getSimilarSongs2`; cached on disk per server with a 7-day refresh;
HTML in biographies sanitised to text + links (no remote images in the webview: artist images go
through the cover scheme). Opt-in Wikipedia/MusicBrainz lookups are a later, separate decision.

Popover (S3.26, `specs/dialog-and-popover.md`), anchored to the clicked name, 400 px wide, max 70%
window height with inner scroll:

```
Artist                                   Album
┌───────────────────────────────┐        ┌───────────────────────────────┐
│ [photo 72] Jack in Water      │        │ [cover 72] The Meaning of     │
│            12 albums · 140 tr │        │            Events · 2021      │
│ Bio, three lines…  Read more  │        │ 11 tracks · 44 min · FLAC     │
│ Similar: [chip][chip][chip]   │        │ Notes, three lines… Read more │
│ [Open artist] [Play top songs]│        │ [Open album] [Play] [Queue]   │
│ [Shuffle]   Last.fm ↗ MB ↗     │        │ Last.fm ↗  MusicBrainz ↗      │
└───────────────────────────────┘        └───────────────────────────────┘
```

- Multi-artist tracks: clicking the artist line first lists each credited artist (menu), then
  opens that artist's popover.
- States: loading (skeleton for bio, actions usable at once from local data), no info ("No
  biography on the server"; still shows local counts and actions), error with Retry.
- "Read more" expands in place (popover grows, then scrolls). External links open in the system
  browser via the opener, never in the webview.
- Focus: it holds actions, so focus moves to the first action on open and returns to the name on
  close (S3.26.3). Escape and outside click close. Pointer-opened: 150 ms scale from the name;
  keyboard-opened: instant.
- The same popovers are reused from the transport bar's title/artist and from Jump results
  (Shift+I "Info").

## Worst case (S5.2)

Lines of 200+ characters wrap, never truncate; CJK and RTL lines; 400-line lyrics; lyrics with
blank lines and instrumental gaps; a chip for `ALAC 24/192`, `WAV 32f/384`, unknown codec; a server
with zero transcoding formats; 1000×700 window.

## Proof (S6)

Headless isolated session, dev Navidrome. Screenshots at 1000×700 and 1440×900 in light, dark,
black: chip (each row of the words table), popover (each state), Split and Immersive with a bright
and a dark cover. Keyboard walk: chip → popover → radios → segments → apply → Escape returns focus.
Contrast numbers for Immersive. `--reduced-motion` run. `ai-look-scan --changed`. Update
`design/master.html` with every new component and state, and DESIGN.md §4 and §9.

## Decisions recorded with this plan (DESIGN.md §9)

- Bundled fonts are now allowed: Trevor asked for popular Google Fonts (20 OFL/Apache fonts,
  bundled locally, loaded only when chosen). The "Never: bundled fonts" rule becomes "Never: remote
  fonts".
- Immersive lyrics use a blurred cover background; glass on chrome stays banned.
- `L` and every keyboard path in these surfaces switch instantly; pointer paths animate.

## 8. Now Playing v2: lyrics by default, and interaction audit (added 2026-11-25)

Trevor, after using the native app: Now Playing "doesn't look like a modern music app"; inside it
"you can't click around properly": seeking by clicking the progress area does nothing, and he can't
get out of Now Playing (even via the lyrics view). Speed is right; now it's design and interaction.

Lyrics direction (to mock up first, then build):
- Lyrics are on by default in Now Playing, not hidden behind a toggle.
- The cover shrinks and the lyrics take the main area (Trevor: lyrics "on the left there").
- Default view is the PATINA iPod style (reference:
  ~/Personal/patina-repos/patina/docs/screenshots/lyrics-simulator/full-lyrics.png): about three
  lines visible: previous line dimmed above, current line large and bold, next line dimmed below;
  lines scroll up smoothly on each change; a soft gradient (from the cover's colours, or fade masks
  top and bottom) behind or around them. Spotify-style is the bar: big type, colour field, calm motion.
- Later: make layout adjustable (3-line vs full list vs Immersive).
- No lyrics: the layout falls back gracefully (bigger cover, no empty hole).

Interaction rules (S4 + DESIGN.md): every visible control responds to pointer and keyboard; nothing
invisible sits above controls; clicking or dragging anywhere on the progress/waveform seeks;
Escape, the collapse button and the back/close affordance always leave Now Playing; overlays close by
Escape, outside click and their close button (S4.3.3).

**Decision (Trevor, 2026-11-25): implement the v2 mockup** (`design/mockups/now-playing-v2.html`).
Benchy's call on the variant: **A · Lyrics left is the default** (Trevor's own sketch, closest to
the iPod), with **B · over colour** and **C · under cover** selectable as lyric layouts in Settings >
Now Playing (replacing Split/Immersive), plus the 3-line / full-list toggle. Lyrics are shown by
default; with no lyrics the layout falls back to the balanced cover view.

## 9. Now Playing v3 (Trevor, 2026-11-26)

Feedback after daily use: "working a lot better".
- **Lyrics: full list only.** Drop the 3-line mode. The current line stays highlighted and auto-follows;
  click a line to seek; manual scroll pauses following and "Back to current line" resumes.
- **Lyrics controls hide away:** a small cog appears only while hovering (or keyboard-focusing) the
  lyrics area; click opens a compact quick menu: layout (Lyrics left / Over colour / Under cover),
  timing offset -0.5 / +0.5 s with the current value, and "Hide lyrics". The cog and menu are
  translucent glass (backdrop of the blurred art, light border, soft shadow). DESIGN.md "Never:
  glass" gets an exception for this floating lyrics menu only (decision recorded in §9 there).
- **Background: blurred, darkened album art** filling Now Playing (heavy blur on a downscaled
  copy done in Rust, darkened with a token scrim so text keeps >= 4.5:1), replacing the current
  gradient, which bands ("choppy"). Add subtle dithering/noise to kill banding if any remains.
- **Ken Burns** on that background during playback: very slow pan and zoom (scale 1.0 to ~1.12,
  30-60 s per drift, eased, random direction per track), paused when playback is paused, off under
  reduced motion, and a Settings > Now Playing toggle "Moving background" (S4.6.11 pause control).
  It must stay cheap: animate a transform on one pre-blurred image, no re-blur per frame; measure
  CPU with it on vs off.
- Cross-fade the background to the new art on track change (320 ms colour cross-fade rule).

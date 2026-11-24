# Symfonium feature research (Pixel 8a, 2026-11-24)

Read-only walk through Symfonium on Trevor's phone via adb. No settings were changed.
Screenshots and UI dumps: `research/symfonium/`.

## Theming ("Theme, font and colors")
- Theme mode: System Light/Dark, Light, Dark, Black, System Light/Black.
- Default color source: System default (Material You wallpaper), Custom color, Custom theme.
- Seed color picker.
- Palette style (Material 3 dynamic scheme variants): TonalSpot, Neutral, Vibrant,
  Expressive, Rainbow(?), FruitSalad, Monochrome, Fidelity, Content.
- Color spec version: 2021 / 2025 (Material color spec revisions).
- Contrast: Very low, Low, Default, High, Very high.
- "Selected theme colors" swatch strip preview.
- Now playing color source: Disabled, Material, Theme mode color, Dominant color, Vibrant color
  (colour extracted from current cover art, applied app-wide while playing).
- Ignore background and surfaces (only tint accents, keep surfaces stable).
- Instant color updates (skip the colour transition animation).
- Typography: selectable font.
=> This is Google's material-color-utilities end to end. Rust port exists (`material-colors` crate).

## Styles and sharing
- "Application style" and "Now playing style": Change style / Import / Save / Browse catalog.
- Community catalog at styles.symfonium.app: Color themes, Now playing styles,
  Full application styles, Icon packs. ~141 customizations, ~67k downloads.
  Popular: "Samsung Music", "TIDAL for Symfonium", "Stellar Material", "FULL COMBO".

## Now playing screen = layout editor
Separate configs for compact player, expanded portrait, expanded landscape. Options include:
- Background style (solid surface / blurred cover etc), overlay gradient + transparency, force black.
- Cover art: style, animated artwork, drop shadow, transition effect on track change, margins,
  rounded %, rotation while playing (vinyl), don't crop, lyrics-over-cover protection,
  horizontal gesture, long-press action.
- Icon overlay slots on cover corners (top-left favourite, top-right cast, bottom-left lyrics...),
  each with action + colour.
- Rows with configurable order and vertical alignment; String 1/2/3 each bound to a field
  (track, album, artist...) with style, size, margins, alignment, marquee, line count, up to 3 icon actions.
- Progress bar style: Waveform (Sharp) etc, fallback style, margins, time display, speed display.
- Volume bar style, rating bar style, text overlay, text colour.
- Swipe up action: show queue. Switch top/bottom bars. Adaptive primary colour.

## Lists
- Item counts, smart filters shown as chips, filter bar, sort arrows.
- Two configurable extra info fields on track rows (duration, user rating...).
- Grid text centering, single-line text style, favourite/offline overlays.
- Swipe right = queue, swipe left = play next. Long press: multi-select or drag.
- Per-page settings for Home, Library, Album, Artist, Genre, Playlist, Search.
- Home: Track mix / Album mix / Decade mix buttons, configurable shelves.

## Playback
- Per-output-device profiles: playback, ReplayGain and DSP configured per output
  (phone speaker, each Bluetooth/USB device, remote playback).
- Fade in/out on play/pause (ms), crossfade, Smart fades (auto crossfade points), fade curves.
- Max bitrate per network (transcoding).
- Played threshold %, skip-count threshold %, resume points (audiobooks/podcasts),
  "Play next" order preservation, retain shuffle/repeat/speed/pitch, Smart flow mode,
  previous-rewinds-first, circular queue, pitch control, speed control.
- Casting: Chromecast, UPnP, Sonos groups.

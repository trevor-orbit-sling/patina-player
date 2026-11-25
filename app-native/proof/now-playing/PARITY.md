# Now Playing parity checklist

References: `NowPlaying.svelte`, `Lyrics.svelte`, `QualityControl.svelte`, `InfoPopover.svelte`,
`Transport.svelte`, the mini route, and `design/plans/2026-11-24-quality-and-lyrics.md`.
An unchecked line identifies an incomplete or incompletely verified requirement.

- [x] Open from transport cover and Ctrl+N; close with Escape; queue overlay.
- [x] Centred cover/info group, uncropped cover, responsive layout, context and next up.
- [ ] Track/album/artist information popovers, actions and focus: ordered multi-artist selection
  is implemented and keyboard selection is proven; not every error/action state was walked.
- [ ] Waveform / Bar preference, transport and volume: implemented; complete keyboard and
  accessible value-interface verification remains.
- [x] Stream quality in Now Playing and transport, availability probes, conversion formats,
  bitrate estimates, apply now/next, loading/error/busy behavior.
- [ ] Split and immersive lyrics: layout, preblur, contrast bound, follow pause/resume,
  seeking, offset, states and L are implemented; not every lyric action was keyboard-walked.
- [ ] Optional 64-band spectrum, defaulting to 30 Hz and stopped when hidden/paused or reduced
  motion: implemented; full-window femtovg redraw and current-build CPU measurement remain.
- [ ] Mini-player view and return implemented; full window-manager behavior is not verified.
- [ ] Keyboard walk with visible focus and all data states: partial interaction coverage only.
- [x] Screen and popovers captured light/dark/black at 1280×800 and 1744×921.
- [x] Spectrum on/off CPU and PSS sampled with load below 8; both exceed the stated targets.

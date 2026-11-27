# TV receiver proof

Headless Chromium loaded the receiver from `/patina-player/cast-receiver/` using a fresh user-data directory. Run `python3 cast-receiver/proof/verify.py` from the repo root to repeat the checks.

| Receiver state | 1920 × 1080 | 1280 × 720 |
| --- | --- | --- |
| Playing with cover | [playing-1920x1080.webp](playing-1920x1080.webp) | [playing-1280x720.webp](playing-1280x720.webp) |
| Track change, 50% crossfade | [crossfade-1920x1080.webp](crossfade-1920x1080.webp) | [crossfade-1280x720.webp](crossfade-1280x720.webp) |
| Paused | [paused-1920x1080.webp](paused-1920x1080.webp) | [paused-1280x720.webp](paused-1280x720.webp) |
| Idle | [idle-1920x1080.webp](idle-1920x1080.webp) | [idle-1280x720.webp](idle-1280x720.webp) |
| Long title and artist | [long-1920x1080.webp](long-1920x1080.webp) | [long-1280x720.webp](long-1280x720.webp) |
| Pale cover | [pale-1920x1080.webp](pale-1920x1080.webp) | [pale-1280x720.webp](pale-1280x720.webp) |
| Very dark cover | [dark-1920x1080.webp](dark-1920x1080.webp) | [dark-1280x720.webp](dark-1280x720.webp) |
| Synced lyrics | [lyrics-1920x1080.webp](lyrics-1920x1080.webp) | [lyrics-1280x720.webp](lyrics-1280x720.webp) |

The crossfade frame freezes the receiver’s 320 ms transition at half opacity. The cover, title, progress bar and queue have a 0 px anchor difference between layers at both sizes. The minimum calculated text contrast across the captured steady states is 5.26:1, using white beneath the actual scrim as the worst possible cover pixel and including the lyric mask at its faintest opacity.

The title aligns with the sleeve’s top edge. The queue card or, in lyric mode, the progress readout aligns with its bottom edge. Both resolutions show nine complete lyric rows with the active cue centered. The run also exercises smooth cue advance, automatic track changes, lyric seeks in both directions, the ten-minute pause dim and resume. The mock produced zero console errors, uncaught exceptions or external requests. Cast hardware playback awaits a hosted receiver and a registered device.

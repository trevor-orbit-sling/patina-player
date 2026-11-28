# TV receiver proof

The [current lyrics and normal-mode gallery](lyrics-calm/README.md) includes both TV sizes, the real-TV feedback comparison and the verification output. The earlier captures below document the original receiver.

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

The 320 ms track crossfade was captured at half opacity with a 0 px anchor difference between the two fixture tracks. Minimum calculated text contrast was 5.01:1 over the worst-case white cover pixel.

The test covers automatic track changes, forward and backward seeks, a ten-minute pause and resume, sender appearance overrides and throwing CAF getters. The local run recorded zero console errors, uncaught exceptions or external requests. [Native comparisons and Chromium paint trace](look/README.md)

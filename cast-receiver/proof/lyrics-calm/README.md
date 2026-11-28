# TV lyrics

In Trevor’s 28 November TV capture of *Climax*, the final phrase sat at the bottom of a column shared with the title, badges, waveform and queue. The new view centres the whole phrase, even when it wraps. At mid-song two quieter lines sit on either side. The sleeve, title, artist · album, waveform and times share the left edge.

| Mock state | 1920 × 1080 | 1280 × 720 |
| --- | --- | --- |
| Wrapped phrase | [1080p](wrapped-1920x1080.webp) | [720p](wrapped-1280x720.webp) |
| Instrumental break | [1080p](gap-1920x1080.webp) | [720p](gap-1280x720.webp) |
| Before the first line | [1080p](intro-1920x1080.webp) | [720p](intro-1280x720.webp) |
| First line | [1080p](first-1920x1080.webp) | [720p](first-1280x720.webp) |
| Last line | [1080p](last-1920x1080.webp) | [720p](last-1280x720.webp) |
| After the last line | [1080p](outro-1920x1080.webp) | [720p](outro-1280x720.webp) |
| Pale sleeve | [1080p](pale-1920x1080.webp) | [720p](pale-1280x720.webp) |
| Dark sleeve | [1080p](dark-1920x1080.webp) | [720p](dark-1280x720.webp) |
| Normal Patina | [1080p](normal-1920x1080.webp) | [720p](normal-1280x720.webp) |

Cast supplies start times only. For phrases spaced more than six seconds apart, the receiver holds the lyric for four seconds and uses breathing dots until the next cue. It releases the final phrase after six seconds or at track end. Reduced motion makes line changes immediate and keeps the dots still.

Run `python3 cast-receiver/proof/verify.py` from the repository root. The local mock checks centring and stable row heights, samples the transform between cues, and exercises seeks, reduced motion, waveform fallback and throwing CAF getters. [Verification output](verify.txt)

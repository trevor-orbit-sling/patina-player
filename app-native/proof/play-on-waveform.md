# Remote desktop waveform captures

The before and after screenshots are from the isolated `just native-interactions --phase play-on` run against its loopback Snapcast PCM fixture. Both show a waveform, as that route continues decoding locally and sends PCM to Snapcast. This does not reproduce Google Cast's media-URL route; its separate CastV2 protocol mock is in `crates/pp-cast/proof/`.

- Before: `play-on-waveform-before.png`
- After the player cache change: `play-on-waveform-after.png`

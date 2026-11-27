# N.14 Google Cast backend proof and integration notes

Reproduce with `just quick pp-cast` from the worktree root. The local test starts an ephemeral loopback TLS mock, not a real receiver or server. It is designed to exercise launch, a rejected FLAC load followed by MP3 fallback and metadata/art, play, pause, seek, volume, mute, polling, finished status, receiver-app loss, stop and close. DNS records and malformed input are exercised as isolated packets. Clippy and all four tests passed on the corrected rerun; see google-cast-check.log for the output. The mock certificate and key are public test fixtures only.

The backend uses the workspace's `rustls` and `serde_json` dependencies with a small CastV2 envelope. It supports Patina's Custom Web Receiver and Google's Default Media Receiver. The receiver selection, fallback and TV metadata are covered by [google-cast-tv.log](google-cast-tv.log).

Integration requirements and limits:

- The app owns queue advancement on `Playback::Ended`. Status probes and stop commands run on the receiver worker. The route stays selected while Patina reconnects if its media session may still be playing.
- Supply receiver-reachable stream and cover URLs, including authentication and a server-generated MP3 URL in `Media::mp3_url` for formats outside the supported MIME list. The sender does not generate or proxy audio; it cannot infer the codec inside an ambiguous container MIME type. Never log the URLs, which may contain credentials. A receiver can fetch them directly.
- Cast receivers commonly use self-signed certificates. TLS verifies the handshake signature but accepts the receiver certificate without authenticating its identity. Connect only to a trusted LAN; this cannot prevent an impersonating receiver from receiving the media URL and its credentials.
- Discovery uses IPv4 mDNS, with follow-up SRV/TXT/A queries; IPv6-only receivers are not supported. An mDNS response must include an id, address and port. LAN multicast/firewall configuration can prevent discovery.
- After a socket failure, Patina re-queries receiver and media status on a fresh connection and resumes control of the original session. A rejected non-MP3 LOAD is retried once with the supplied MP3 URL. The dropout mock and its command ordering are recorded in [google-cast-dropout.log](google-cast-dropout.log).

## Two-minute manual Chromecast / Google speaker check

1. Start a track in Patina. Open **Play on**, select the Chromecast or Google speaker, and confirm that only the receiver is audible. Check the device name and accent Cast glyph in Now Playing.
2. Pause, resume, seek, and move the volume slider. Confirm the receiver responds and the track keeps playing there.
3. Briefly disconnect the Patina computer from the network while leaving the receiver online. Confirm Patina stays silent. Reconnect and confirm Patina can pause the same track without starting it again.
4. Select **This computer**. Confirm the receiver goes quiet before computer audio resumes. If Patina cannot reach the receiver, it should keep the remote route and show an error. Reconnect and retry.

Record the device model, firmware and outcome.

## Slow loads and rapid skips

The Patina receiver receives Next up as a paused queue preview with a preload
hint. Patina advances the desktop queue on `IDLE/FINISHED` from the current
media session. The local audio engine stays paused during Cast playback.
Short bursts of skips settle for 250 ms before the sender loads the final
selection.

The mock holds a FLAC LOAD open for 15 seconds and sends a preview status
before acknowledging it. The sender allows up to 35 seconds for the reply and
services heartbeats during the wait. An empty acknowledgment, an interrupted
status, and a failure for an earlier request never trigger MP3. An explicit
failure for the selected request or its media session allows one MP3 retry.

[CastV2 and application regression output](google-cast-load.log)

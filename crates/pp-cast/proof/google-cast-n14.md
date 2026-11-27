# N.14 Google Cast backend proof and integration notes

Reproduce with `just quick pp-cast` from the worktree root. The local test starts an ephemeral loopback TLS mock, not a real receiver or server. It is designed to exercise launch, a rejected FLAC load followed by MP3 fallback and metadata/art, play, pause, seek, volume, mute, polling, finished status, receiver-app loss, stop and close. DNS records and malformed input are exercised as isolated packets. Clippy and all four tests passed on the corrected rerun; see google-cast-check.log for the output. The mock certificate and key are public test fixtures only.

Implementation choice: [rust_cast 0.21.0](https://docs.rs/crate/rust_cast/0.21.0/source/Cargo.toml.orig) uses rustls and is MIT licensed, but adds protobuf runtime and build-time code generation; discovery is only an example/dev dependency. This backend uses existing workspace rustls plus a small CastV2 protobuf/JSON envelope, retaining the shared synchronous renderer interface without those dependencies. The tradeoff is that Patina must maintain and test this limited protocol implementation itself. The protocol is deliberately limited to the Default Media Receiver; it is not a general Cast SDK. No new system libraries or Tauri capabilities are needed. `rustls` and `serde_json` are already present in the workspace lockfile; their direct pp-cast declarations must be merged with the other backends' manifest changes.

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

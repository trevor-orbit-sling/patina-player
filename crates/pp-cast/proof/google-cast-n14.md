# N.14 Google Cast backend proof and integration notes

Reproduce with `just quick pp-cast` from the worktree root. The local test starts an ephemeral loopback TLS mock, not a real receiver or server. It is designed to exercise launch, a rejected FLAC load followed by MP3 fallback and metadata/art, play, pause, seek, volume, mute, polling, finished status, receiver-app loss, stop and close. DNS records and malformed input are exercised as isolated packets. Clippy passed; one test assertion comparing JSON number representations failed and has been corrected. The rerun is queued behind the shared cargo lane; see google-cast-check.log for its status. The mock certificate and key are public test fixtures only.

Implementation choice: [rust_cast 0.21.0](https://docs.rs/crate/rust_cast/0.21.0/source/Cargo.toml.orig) uses rustls and is MIT licensed, but adds protobuf runtime and build-time code generation; discovery is only an example/dev dependency. This backend uses existing workspace rustls plus a small CastV2 protobuf/JSON envelope, retaining the shared synchronous renderer interface without those dependencies. The tradeoff is that Patina must maintain and test this limited protocol implementation itself. The protocol is deliberately limited to the Default Media Receiver; it is not a general Cast SDK. No new system libraries or Tauri capabilities are needed. `rustls` and `serde_json` are already present in the workspace lockfile; their direct pp-cast declarations must be merged with the other backends' manifest changes.

Integration requirements and limits:

- Register `pp_cast::GoogleCast` as `Renderer` for `Protocol::GoogleCast`. The app owns queue advancement on `Playback::Ended`, polling, and local hand-back on errors. Each call performs bounded blocking I/O and belongs on a worker thread.
- Supply receiver-reachable stream and cover URLs, including authentication and a server-generated MP3 URL in `Media::mp3_url` for formats outside the supported MIME list. The sender does not generate or proxy audio; it cannot infer the codec inside an ambiguous container MIME type. Never log the URLs, which may contain credentials. A receiver can fetch them directly.
- Cast receivers commonly use self-signed certificates. TLS verifies the handshake signature but accepts the receiver certificate without authenticating its identity. Connect only to a trusted LAN; this cannot prevent an impersonating receiver from receiving the media URL and its credentials.
- Discovery uses IPv4 mDNS, with follow-up SRV/TXT/A queries; IPv6-only receivers are not supported. An mDNS response must include an id, address and port. LAN multicast/firewall configuration can prevent discovery.
- A failed session reports an error for the app to perform hand-back. No automatic reconnection or receiver codec negotiation is performed; a rejected non-MP3 LOAD is retried once with the supplied MP3 URL. This mock cannot establish compatibility with a physical device.

## Two-minute manual Chromecast / Google speaker check

On a trusted LAN with a test server and a Chromecast or Google speaker, after app integration:

1. Open Play on; confirm the named device appears, select it, and start a track. Confirm sound, title, artist, album and cover on a screen-capable receiver.
2. Pause and resume; seek to the middle; change volume and mute/unmute. Confirm receiver and app agree.
3. Play a source requiring MP3 transcoding; confirm it plays. Let a short track finish and confirm the next queue item starts once.
4. Disconnect or power off the receiver during playback; confirm a useful error and local hand-back. Reconnect, select it again, then switch back to local and confirm the receiver stops.

Record device model, firmware, source formats and outcome; the mock proof does not replace this check.

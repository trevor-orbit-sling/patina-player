# Play on

Open **Play on** in the native transport or Now Playing. Choose **This computer** to return to local playback. Patina owns the queue in every mode. Receiver loss returns playback to the local output at the last known position, if that output is available.

- **Google Cast** discovers Default Media Receiver devices on the local network. The receiver fetches the stream and artwork directly from Subsonic using the configured authentication. Use a server address the receiver can reach and, for HTTPS, a certificate it trusts. Patina retries a rejected format with the server's MP3 transcode. Cast TLS verifies the handshake signature and accepts the receiver's self-signed certificate. Use devices on a trusted LAN. [Two-minute physical receiver check](proof/google-cast-n14.md#two-minute-manual-chromecast--google-speaker-check)
- **Sendspin (experimental)** discovers Sendspin servers. Patina sends post-DSP audio as a Sendspin source. The Sendspin server routes audio to synced speakers. This preview supports unpaired sources and the operator pairing-token flow. Music Assistant requires pairing and an enabled Live Input for Patina. [Isolated Sendspin reference proof](../../proofs/sendspin/README.md)
- **Snapcast** sends post-DSP PCM to a Snapserver TCP source and adjusts the volume of clients on that stream through JSON-RPC. Configure the source for `48000:16:2` and assign playback clients to it. [Isolated Snapserver and snapclient proof](proof/README.md)

## Snapcast configuration

The default source ID is `Patina`, the default source port is `4953`, and the default JSON-RPC port is `1705`. To use a specific configuration, set these environment variables for the native app.

| Variable | Value |
| --- | --- |
| `PATINA_SNAPCAST_SERVER` | Explicit JSON-RPC socket address, for example `192.168.1.24:1705` |
| `PATINA_SNAPCAST_SOURCE` | TCP PCM source socket address, for example `192.168.1.24:4953` |
| `PATINA_SNAPCAST_STREAM` | ID of the configured stream |


## Sendspin pairing

Select the discovered Sendspin server once to create Patina's source identity and pairing token. The default token path is `$XDG_CONFIG_HOME/patina-player/sendspin-identity.pairing-token`, with `~/.config` as the default configuration directory. Set `PATINA_SENDSPIN_IDENTITY` to choose another identity path. Enter the protected token in the server's Sendspin pairing flow, enable the Patina Live Input, then select the server again.

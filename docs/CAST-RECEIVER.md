# Patina on the TV

Trevor has registered **Patina Player** as an unpublished Custom Web Receiver. Its App ID is `A9E4F378` and its registered HTTPS URL is [trevor-orbit-sling.github.io/patina-cast-receiver/](https://trevor-orbit-sling.github.io/patina-cast-receiver/).

## Put it on the Chromecast

1. **Host the receiver.** The registered GitHub Pages URL serves the contents of `cast-receiver/` at its root. Keep `index.html`, CSS, JS and assets together. Open the registered URL with `?mock` to check the deployment. [GitHub Pages publishing sources](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site)
2. **Register a test device.** Google charges US$5 once for the developer account. Trevor has completed account and application registration. Under **Devices → Add New Device**, enter the Chromecast’s serial and a description. Allow at least 15 minutes, wait for **Ready for Testing**, then power-cycle the Chromecast. An unpublished App ID works on registered test devices. [Cast SDK Developer Console](https://cast.google.com/publish/) · [Google’s registration instructions](https://developers.google.com/cast/docs/registration)
3. **Test, then publish later.** Launch the configured App ID from Patina on the same network. Check cover art, track changes, pause/resume, seek, volume, and queue control from the sender and Google Home. When ready for other devices, complete the app listing and publish the receiver in the console.

## Sender handoff

In **Settings → Casting**, choose Patina, Patina with lyrics, or Google standard. The choice applies the next time Patina connects. The Patina modes launch `A9E4F378`. Google standard uses `CC1AD845`, which also takes over if the Patina launch fails.

Use **Find devices** to discover Chromecast on your local network. If discovery misses the device, choose **Google Cast** under **Add by address** and enter the receiver’s IP address. The sender uses CastV2 on TCP 8009 unless you enter a port. [Google Cast discovery](https://developers.google.com/cast/docs/discovery)

Patina and Patina with lyrics require an HTTPS music server. When the active server uses HTTP, the sender launches Google standard directly. If you switch to an HTTP server while casting to the Patina screen, the sender switches to Google standard before loading the HTTP track. **Settings → Casting** shows the reason and keeps your saved TV screen preference for HTTPS servers.

While connected, use **Stop casting** in Play on, Now Playing, or Settings → Casting. Patina stops the remote session and returns to the same track and position on this computer, paused. If the TV app is reachable but playback drops out, **Retry track** loads the same track at the last known position.

The sender keeps one TLS connection while the receiver is responding. It sends a platform PING every five seconds and treats any incoming Cast message as a sign the receiver is still reachable. After 15 seconds without traffic, it reconnects and looks for the existing app and media session. Rejoining a session preserves its playback position and sends no new LOAD.

Keep the existing music metadata (`metadataType: 3`, `title`, `artist`, `albumName`, `images[].url`). Send optional fields on **`media.customData`** for each item, including a retry in a different format. Report the quality actually playing.

```json
{
  "quality": "FLAC 24/44.1",
  "accent": "#e88a64",
  "font": "Noto Sans",
  "radius": 12,
  "waveform": [0.12, 0.24, 0.58, 0.91],
  "theme": {
    "surface": "#282331",
    "onSurface": "#f0e7f1",
    "onSurfaceVariant": "#d5c5d8",
    "primary": "#edbada"
  },
  "lyrics": [
    { "t_ms": 1200, "line": "The ferry leaves before the light" },
    { "t_ms": 6800, "line": "One last lamp along the quay" }
  ]
}
```

Patina sends the current item and a paused preview of the next item through a standard Cast queue. Patina starts the next track according to its playback queue. With timestamped lyrics, the sleeve, track details, waveform and times sit together on the left. The right column centres the current lyric. In the normal Patina view, Next up appears below the waveform when a queue preview is available. The accent comes from the same Rust colour engine and cover as the desktop primary colour. Use device-reachable stream and cover URLs. [CAF queueing](https://developers.google.com/cast/docs/web_receiver/queueing)

### Per-track appearance

| Field | Sender value | Receiver behaviour |
| --- | --- | --- |
| `font` | `"Noto Sans"`, `"Inter"`, or `"JetBrains Mono"` | Local variable fonts with Latin and Latin Extended coverage. The native default is System, which resolves to Noto Sans on the reference desktop. The TV uses bundled Noto Sans by default and JetBrains Mono for playback times. |
| `radius` | A finite number of desktop pixels, clamped to 0–24 | Defaults to 12. Send the native art radius (`12 × shape-scale`). At 1080p this becomes 24 TV pixels by default. The badge and queue row use half the art radius and the thumbnail uses one third. |
| `theme` | An object with optional `surface`, `onSurface`, `onSurfaceVariant`, `primary` strings in `#RRGGBB` | Surface colours the field behind the sleeve, onSurface colours the title and active lyric, onSurfaceVariant colours the quieter text, and primary colours the playback status and progress. Send a coordinated high-contrast palette for Omarchy. |
| `waveform` | Optional array of about 200 normalised RMS values from `0` to `1` | Draws rounded bars using the desktop waveform proportions, with the played section in the accent colour. CAF clock updates move a clipped overlay; they do not redraw the bars. When absent or invalid, the receiver uses its plain progress bar. The sender omits it when the cached analysis is not ready, and LOAD is not held while analysis runs. |

Appearance applies only to the current media item. Omitted or malformed fields fall back independently. The default dark verdigris roles are surface `#0e1513`, onSurface `#dde4e1`, onSurfaceVariant `#bec9c5` and primary `#83d5c6`. With artwork, the receiver blurs the sleeve once at 256 × 256 and applies the native 70% black scrim. An explicit surface tints the scrim. A valid theme primary takes precedence over the existing accent, then the cover-derived accent, then the fallback primary.

The three font families and their SIL Open Font Licences ship in [receiver assets](../cast-receiver/assets/).

## Local preview and proof

From the repo root, run `python3 -m http.server --bind 127.0.0.1 8080` and open `http://127.0.0.1:8080/cast-receiver/index.html?mock`. The mock cycles two local sleeves every 16 seconds. Right Arrow advances and Space toggles pause. Append `&scene=paused`, `idle`, `long`, `pale`, `dark` or `lyrics` to select a fixture. For a specific lyric moment, add `&scene=lyrics&at=94` to `?mock` (seconds). Add `&cover=pale` or `&cover=dark` to check another sleeve.

Run `python3 cast-receiver/proof/verify.py` with Chromium and browser-harness installed to regenerate the [TV screenshots](../cast-receiver/proof/README.md). The test serves the registered sub-path on loopback using a fresh headless profile. Real-device verification requires the hosted page, sender configuration and Trevor’s registered Chromecast.

Run `just cargo test -p pp-cast three_minutes_of_cast_playback_keeps_one_tls_connection -- --ignored --nocapture` for the three-minute CastV2 TLS mock. The test checks that delayed status and non-heartbeat traffic keep the same connection and media session.

### Mock artwork and licence

The two mock sleeves were generated for Patina with OpenAI ImageGen from text prompts alone. `mock/night-ferry.webp` depicts a woodcut ferry crossing beneath an orange sun. `mock/tidal-atlas.webp` depicts a pale, printed tidal chart. `mock/after-dark.webp` is a test variant made in ImageMagick by converting the Night Ferry sleeve to grayscale and multiplying its brightness by 0.10.

Patina distributes all three fixtures under the app’s **GPL-3.0-only** licence. OpenAI assigns its rights, if any, in generated output to the customer. [Project licence](../LICENSE) · [OpenAI Services Agreement, §4.1](https://openai.com/policies/services-agreement/)

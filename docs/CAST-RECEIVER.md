# Patina on the TV

Trevor has registered **Patina Player** as an unpublished Custom Web Receiver. Its App ID is `A9E4F378` and its registered HTTPS URL is [trevor-orbit-sling.github.io/patina-player/cast-receiver/](https://trevor-orbit-sling.github.io/patina-player/cast-receiver/).

## Put it on the Chromecast

1. **Host the receiver.** Once the GitHub repo exists, open **Settings → Pages → GitHub Actions** and choose the static-site workflow. Stage the repo’s `cast-receiver/` directory **inside** the Pages artifact as `cast-receiver/`, keeping `index.html`, the CSS, JS and assets together. The artifact root corresponds to `/patina-player/`. Preserve any existing Pages content. Open the registered URL with `?mock` to check the deployment. [GitHub Pages publishing sources](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site)
2. **Register a test device.** Google charges US$5 once for the developer account. Trevor has completed account and application registration. Under **Devices → Add New Device**, enter the Chromecast’s serial and a description. Allow at least 15 minutes, wait for **Ready for Testing**, then power-cycle the Chromecast. An unpublished App ID works on registered test devices. [Cast SDK Developer Console](https://cast.google.com/publish/) · [Google’s registration instructions](https://developers.google.com/cast/docs/registration)
3. **Test, then publish later.** Launch the configured App ID from Patina on the same network. Check cover art, track changes, pause/resume, seek, volume, and queue control from the sender and Google Home. When ready for other devices, complete the app listing and publish the receiver in the console.

## Sender handoff

The current CastV2 sender launches `CC1AD845` and loads individual tracks with a stream URL, MIME type, music metadata and optional duration and cover. Use the configured App ID for **launch, application selection and session polling**. When the setting is empty, keep using the Default Media Receiver (`CC1AD845`).

Keep the existing music metadata (`metadataType: 3`, `title`, `artist`, `albumName`, `images[].url`). Send optional fields on **`media.customData`** for each item, including a retry in a different format. Report the quality actually playing.

```json
{
  "quality": "FLAC 24/44.1",
  "accent": "#e88a64",
  "lyrics": [
    { "t_ms": 1200, "line": "The ferry leaves before the light" },
    { "t_ms": 6800, "line": "One last lamp along the quay" }
  ]
}
```

CAF owns playback and standard media commands. To populate **Next up**, deliver the upcoming items through a standard Cast queue with per-item metadata. Single-item loads leave the card hidden. Timestamped lyrics replace the card and follow playback and seeks. The TV uses the supplied accent or samples the cover and lightens the result for contrast. Use device-reachable HTTPS stream and cover URLs. Allow the Pages origin in the media server’s CORS configuration so the receiver can read cover pixels. [CAF queueing](https://developers.google.com/cast/docs/web_receiver/queueing)

## Local preview and proof

From the repo root, run `python3 -m http.server --bind 127.0.0.1 8080` and open `http://127.0.0.1:8080/cast-receiver/index.html?mock`. The mock cycles two local sleeves every 16 seconds. Right Arrow advances and Space toggles pause. Append `&scene=paused`, `idle`, `long`, `pale`, `dark` or `lyrics` to pin a fixture.

Run `python3 cast-receiver/proof/verify.py` with Chromium and browser-harness installed to regenerate the [TV screenshots](../cast-receiver/proof/README.md). The test serves the registered sub-path on loopback using a fresh headless profile. Real-device verification requires the hosted page, sender configuration and Trevor’s registered Chromecast.

### Mock artwork and licence

The two mock sleeves were generated for Patina with OpenAI ImageGen from text prompts alone. `mock/night-ferry.webp` depicts a woodcut ferry crossing beneath an orange sun. `mock/tidal-atlas.webp` depicts a pale, printed tidal chart. `mock/after-dark.webp` is a test variant made in ImageMagick by converting the Night Ferry sleeve to grayscale and multiplying its brightness by 0.10.

Patina distributes all three fixtures under the app’s **GPL-3.0-only** licence. OpenAI assigns its rights, if any, in generated output to the customer. [Project licence](../LICENSE) · [OpenAI Services Agreement, §4.1](https://openai.com/policies/services-agreement/)

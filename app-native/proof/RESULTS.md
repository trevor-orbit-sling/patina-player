# N.5 native shell proof

The production Slint window ran on a private Wayland socket in headless Mutter. The harness gave it a separate D-Bus session, XDG directories, Secret Service, PipeWire instance and null audio sink. The preflight and exit checks found no mounts under the private runtime directories.

## First launch and desktop integration

| Interaction | Observed result |
| --- | --- |
| Connect to the dev Navidrome at `127.0.0.1:4533` | The HTTP opt-in gated credentials. The form distinguished an unreachable endpoint and a rejected password. The valid probe reported `navidrome 0.64.2 (10114574) · 7 extensions`. |
| Trust a certificate | The displayed SHA-256 matched the generated certificate of a private loopback TLS endpoint forwarding the dev server's capabilities. Explicit trust made the next HTTPS test succeed. |
| Continue while syncing | The app reached Appearance and then Home while the library sync continued. The completion event read `Synced · 8003 albums · 100006 tracks fetched`. Both totals appeared in the sidebar. A literal credential scan of the proof's app config, mirror and state directory found no match. |
| Navigate by keyboard | Ctrl+K opened Jump. Escape dismissed it. Back and Forward restored the Settings tab as well as the route. The queue opened and closed, and a second `--show` invocation returned while the original instance stayed alive. |
| Use native window controls | Virtual pointer input generated `xdg_toplevel.move`, eight separate resize operations and `xdg_toplevel.show_window_menu`. Double-click maximized to 1920×1200 and restored 1280×800. The last resize persisted at 1164×684. Wayland manages absolute placement. |
| Change desktop policies | The private Settings portal's `close:minimize,maximize` value produced the requested order. The sway environment had zero decoration buttons. |
| Edit Server settings | Renamed the active profile, tested the saved keyring credential, saved the edited connection and cancelled removal. |
| Edit Appearance | Switching the private Omarchy palette changed the seed from `#88553d` to `#24786b` at runtime. Settings persisted the custom seed `#6a8c96`, Expressive, 2025, Very high contrast, Dominant, Inter, both surface/update switches and the bar transport style. |
| Play two albums | The private MPRIS player reported `Playing · Glass Choir · Night Lines — Study`. On switching to Ochre Studies the cover-derived seed changed from `#6997ac` to `#c07f48`. |

The shared dev server returned no cover IDs across its 8,003 albums. The cover and screenshot proof therefore used a second loopback instance of the same Navidrome binary, six generated FLAC tracks and six original covers. Full-library sync and release measurements used the shared dev server.

## Window captures

Mutter recorded the focused app window over PipeWire. The capture script checked the accessible frame dimensions before cropping the unscaled window stream. The wider captures include the queue.

| Mode | 1280×800 | 1744×921 |
| --- | --- | --- |
| Light | [Window](light-1280x800.png) | [Window and queue](light-1744x921.png) |
| Dark | [Window](dark-1280x800.png) | [Window and queue](dark-1744x921.png) |
| Black | [Window](black-1280x800.png) | [Window and queue](black-1744x921.png) |

## Release measurement

The synced Home window ran at 1280×800. The first-frame timer starts at process launch and stops on femtovg’s first `AfterRendering` acknowledgement. Idle memory is the median of five one-second process-tree PSS samples after incremental sync settled. The release binary SHA-256 is `32d6300c1a71ebe25cc6daf72bbbc5bd5ced914e53b612685712e109def45b7c`.

| Release workload | Idle PSS | First-frame proxy |
| --- | --- | --- |
| Native shell, synced Home | 105.83 MiB at max load 7.95 | 300.2 ms at max load 7.95 |
| Neutral Slint bake-off, Albums | 75.7 MiB at load 1.30 | 355 ms at load 1.00 |
| Neutral Tauri bake-off, Albums | 404.6 MiB at load 1.10 | 3,168 ms at load 1.10 |

This run exceeded both Phase N targets of <100 MiB idle and <300 ms to first frame. The shell runs the account, sync and desktop services. The Slint spike renders an Albums workload, and the Tauri proxy uses a WebDriver visible-state acknowledgement. The data cover one eligible shell launch and do not isolate the cost of individual services. [Raw samples](performance.json) · [Bake-off scorecard](../../design/plans/2026-11-24-native-bakeoff.md)

## Build checks

`just quick patina-player-native` passed crate Clippy and the page history regression test. The single machine-locked `just check` invocation passed formatting, workspace Clippy and 94 Rust tests (12 ignored by their suites). It stopped at cargo-deny because the new manifest had three unversioned path dependencies. Commit `493443a` declares their existing locked versions. The remaining stages then passed individually:

```text
cargo metadata --locked --no-deps --format-version=1
cargo deny check
advisories ok, bans ok, licenses ok, sources ok
cd app && pnpm check && pnpm build
svelte-check found 0 errors and 0 warnings
Wrote site to "build"
```

[Selected acceptance output](session.log)

## Reproduce

Start with the repo's seeded dev Navidrome at port 4533. Use a fresh proof profile name for the first-run walk. Scratch profiles and generated media live in `target/native-proof`. The capture helper uses the Fedora system Python with PyGObject and Pillow.

```sh
(cd app && pnpm install --frozen-lockfile)
just quick patina-player-native
cargo build --locked -p patina-player-native
proof() { app/proof/tools/headless.sh env PYTHONDONTWRITEBYTECODE=1 /usr/bin/python3 -u "app-native/proof/$1.py"; }
export PP_PROOF_PROFILE=native-onboarding
proof onboard
proof keyboard
proof pointer
proof desktop
/usr/bin/python3 app-native/proof/art-server.py --prepare
PP_PROOF_PROFILE=native-covers proof screens
flock "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" cargo build --locked --release -p patina-player-native
proof measure
PP_HEADLESS_SIZE=1920x1600 proof appearance
PP_HEADLESS_SIZE=1920x1600 proof server
```

The Jump search contents, quality picker and detailed browse screens belong to later N.5 slices. The shell provides their entry points and page registry. [Page integration guide](../ARCHITECTURE.md)

# Patina Player

A native Linux music player for Navidrome and other Subsonic servers. Browse your library from a local index, jump to a track with **Ctrl+K**, and listen to albums gaplessly.

**Beta.** Patina Player is in public beta. It's in daily use, but expect rough edges and please [report issues](https://github.com/trevor-orbit-sling/patina-player/issues).

[Install](#install) · [Build from source](#build-from-source) · [How it works](#how-it-works)

![Patina Player showing album covers on Home and the next tracks in the queue](docs/screenshots/home.webp)

Patina Player is part of PATINA, Trevor Anderson’s Rust firmware project for the iPod. [Symfonium](https://symfonium.app/), the Android music player, inspired its album browsing, playback controls and artwork colours. The two projects are independent.

**Written in safe Rust.** All of Patina Player's own code, about 45,000 lines of Rust, forbids `unsafe`. The workspace sets `unsafe_code = "forbid"`, so the compiler rejects any unsafe block we might add. The one exception is the code the Slint compiler generates from our interface files, which is fenced into a single module in [`pp-ui`](crates/pp-ui/src/lib.rs). As in any Rust program, some libraries we depend on, such as audio output and windowing, use `unsafe` internally.

After the first sync, you can browse and search your music from a local index. Your password stays in the desktop’s Secret Service keyring. Server writes start off. You can turn on play reporting and still keep your favourites local. Choose the permissions for each server in **Settings → Server**.

## Listening

- **For You** shows tracks you keep coming back to and albums you haven’t played. Play a whole shelf, shuffle it or add it to the queue.
- **Albums** play gaplessly. Match loudness with ReplayGain, set the EQ for your headphones or crossfade between songs. Smart fades preserve the joins between consecutive tracks on an album.
- **Jump** searches your local library. Press **Ctrl+K**, type a title or artist, then press **Enter** to open it. **Shift+Enter** plays it now and **Ctrl+Enter** puts it next in the queue.

| For You | Album | Jump |
| --- | --- | --- |
| [![For You showing On repeat and Never played](docs/screenshots/for-you.webp)](docs/screenshots/for-you.webp) | [![Night Ferry with its eight tracks in album order](docs/screenshots/album.webp)](docs/screenshots/album.webp) | [![Jump results for Night Ferry with keyboard shortcuts](docs/screenshots/jump.webp)](docs/screenshots/jump.webp) |

- **Play on** sends music to a Chromecast, Google TV or Google speaker, or to a Snapcast multiroom server. Your queue, media keys and volume follow it, and **Stop casting** brings playback back to the computer.
- **Music folders** let you play files on this computer when you don't run a server. Add a folder in **Settings → Library**; new files appear by themselves.

Open **Now Playing** from the transport bar to follow synced lyrics over the blurred cover. Click a line to hear it again.

![The current lyric highlighted over the artwork for Night Ferry](docs/screenshots/now-playing.webp)

On a TV, Patina shows its own Now Playing screen with the cover, waveform and synced lyrics. Choose **Patina**, **Patina with lyrics** or Google's standard screen in **Settings → Casting**.

![Synced lyrics on a TV beside the cover and waveform](docs/screenshots/tv-lyrics.webp)

In **Settings → Appearance**, pick a Material palette from the playing cover, choose a seed colour or follow your Omarchy theme. You can tint the covers too. Adjust the strength or keep the original art in Now Playing.

| Appearance | Albums with artwork tint enabled |
| --- | --- |
| [![Appearance settings with Match Omarchy theme enabled](docs/screenshots/appearance.webp)](docs/screenshots/appearance.webp) | [![Album covers in the warm colours of the active Omarchy theme](docs/screenshots/tinted-artwork.webp)](docs/screenshots/tinted-artwork.webp) |

## Install

Download the latest packages for x86_64 and aarch64 Linux from the [GitHub Releases page](https://github.com/trevor-orbit-sling/patina-player/releases), or [build from source](#build-from-source). Each file has a minisign signature; the public key is [packaging/minisign.pub](packaging/minisign.pub). Supported systems are **Ubuntu 24.04+, Debian 13+, Fedora and Arch**. Release builds target glibc 2.39 and use the desktop’s windowing, font and audio libraries.

| Format | After downloading the package |
| --- | --- |
| AppImage | Run `chmod +x patina-player-*-x86_64.AppImage`, then `./patina-player-*-x86_64.AppImage`. |
| Debian / Ubuntu | `sudo apt install ./patina-player_*_amd64.deb` |
| Fedora | `sudo dnf install ./patina-player-*.x86_64.rpm` |
| Arch / Omarchy | The AUR packages are coming shortly after this release. `patina-player-bin` uses the release binary and `patina-player` builds from source. |

On **aarch64**, use the `aarch64` AppImage or RPM, or the `arm64` Debian package. The player runs on an M1 Mac under Arch Linux ARM. 
### Windows and macOS (beta)

Releases that offer Windows and macOS list the two files below next to the Linux packages. If the latest release does not have them, they are not out yet. They are an early beta and are **not signed**, so your system warns you the first time. Check that the file came from this repository's Releases page before you go past the warning.

| System | File | Install |
| --- | --- | --- |
| Windows 10 or 11, 64-bit Intel or AMD | `patina-player-*-windows-x86_64-setup.exe` | Run it. It installs for your account only and needs no administrator password. |
| macOS 14.2 or later, Apple silicon or Intel | `patina-player-*-macos-universal.dmg` | Open it and drag Patina Player to Applications. |

- **Windows** says "Windows protected your PC". Choose **More info**, then **Run anyway**. If Smart App Control is on, Windows 11 blocks unsigned apps and offers no way past.
- **macOS** says it could not verify Patina Player. Close that message, open **System Settings → Privacy & Security**, scroll down, click **Open Anyway** and confirm. macOS then asks whether Patina may find devices on your local network. Allow it if your music server or speakers are on your home network. After an update, macOS can ask for these permissions again because the app is unsigned.
- On Windows without a working OpenGL graphics driver, Patina switches to a simpler drawing mode without rounded cover corners, shadows and some animations. To choose yourself, set the environment variable `PATINA_RENDERER` to `opengl` or `software`.
- To uninstall on Windows, use **Settings → Apps → Installed apps**. On macOS, move Patina Player from Applications to the Bin. Your settings stay on the computer.

## Build from source

Start from a checkout or unpack the source archive. We tested these package lists in fresh x86_64 Podman containers with the pinned Rust toolchain. Ubuntu 24.04 built the release binary. Debian 13, Fedora 45 and Arch Linux built the debug binary.

**Debian 13 / Ubuntu 24.04**

```sh
sudo apt update
sudo apt install --no-install-recommends build-essential ca-certificates curl pkg-config \
  cmake clang libclang-dev libasound2-dev libpipewire-0.3-dev libdbus-1-dev \
  libglib2.0-dev libfontconfig1-dev libegl-dev libwayland-dev libx11-dev libxkbcommon-x11-dev
```

**Fedora 45**

```sh
sudo dnf install gcc gcc-c++ make ca-certificates curl-minimal pkgconf-pkg-config \
  cmake clang clang-devel alsa-lib-devel pipewire-devel dbus-devel glib2-devel \
  fontconfig-devel libglvnd-devel wayland-devel libX11-devel libxkbcommon-x11-devel
```

**Arch Linux**

```sh
sudo pacman -Syu --needed base-devel ca-certificates curl pkgconf cmake clang \
  alsa-lib libpipewire glib2 fontconfig libglvnd wayland libx11 libxkbcommon-x11
```

Install rustup if you need it, then build from the repository root. The repository pins the compiler version in [rust-toolchain.toml](rust-toolchain.toml).

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- --default-toolchain none
. "$HOME/.cargo/env"
cargo build --release --locked -p patina-player-native
./target/release/patina-player-native
```

If you use `just`, run `just cargo build --release --locked -p patina-player-native` to take the shared build lock.

For local packages, install `cargo-deb`, `cargo-generate-rpm`, RPM’s `find-requires` and `appimagetool`, then run `PATINA_SKIP_NATIVE_BUILD=1 just bundle` after the release build above. These packages use your system’s glibc. See the [release guide](packaging/RELEASE.md) for distribution builds and signing.

## How it works

```mermaid
flowchart LR
    UI["app-native · Slint"] <--> App["pp-app"]
    App <--> Library["pp-library · SQLite"]
    Library <-->|sync| Client["pp-subsonic"]
    Client <--> Server["Music server"]
    App --> Audio["pp-audio"]
    Server -->|stream| Audio
    Audio --> Output["Audio device"]
```

The Slint window sends actions to `pp-app`, the UI-independent Rust core. `pp-subsonic` talks to the server. `pp-library` mirrors its catalogue in SQLite so browsing and Jump can read from disk. `pp-audio` decodes with Symphonia and handles gapless playback, ReplayGain, EQ and crossfades.

The other crates in [crates/](crates/) include `pp-theme` for Material 3 colours, `pp-desktop` for MPRIS, desktop portals and Omarchy, `pp-ui` for shared Slint controls. The [native shell](app-native/ARCHITECTURE.md) lives in `app-native/`.

### Engineering evidence

- **Safety.** No hand-written `unsafe` anywhere in the workspace: every crate inherits `unsafe_code = "forbid"` from [Cargo.toml](Cargo.toml). The interface crate relaxes it to `deny` only so the generated Slint bindings can be fenced off with one `allow`.
- **Memory.** With the album grid open and idle, the Slint prototype used 75.7 MiB of proportional set size (system load 1.30). The Tauri/WebKit prototype used 404.6 MiB (load 1.10). Both tests used the same headless session setup and an album grid with about 8,000 albums. [Measurements and test conditions](design/plans/2026-11-24-native-bakeoff.md)
- **Playback.** The audio tests compare the decoded 24-bit FLAC album against the source PCM, sample by sample, across track boundaries. [Playback integration tests](crates/pp-audio/tests/playback.rs)
- **Packaging.** The release workflow installs and launches the Debian and RPM packages on Ubuntu, Debian and Fedora on x86_64 and aarch64. It also tests the binary AUR recipe on x86_64. A [second workflow](.github/workflows/desktop-packages.yml) installs and starts the Windows and macOS packages before a release can be drafted. [Release workflow](.github/workflows/release.yml)

## Development

Use the [local Navidrome fixture](dev/navidrome/README.md) for development. `just navidrome-up` starts the container on `127.0.0.1:4533`. Run `just navidrome-seed` to generate the large test library, and `just navidrome-down` to stop it.

| Command | Purpose |
| --- | --- |
| `just quick pp-audio` | Run Clippy and tests for one crate. |
| `just native-interactions` | Exercise the native player against the seeded server in a private headless session. |
| `scripts/check-windows.sh pp-audio` | Type-check crates for Windows in a Podman container. |
| `just check` | Check formatting, lint and test the workspace, and audit dependencies. Requires `cargo-deny`. |

On a shared machine, use the locked `just` recipes. They run one Cargo build at a time across worktrees, with four compiler jobs. Keep hand-written Rust free of `unsafe`. Use a separate profile, session bus and audio sink for UI tests. Leave personal servers and desktop sessions out of proofs. For a bug report, include the version and the steps to reproduce it. [Contributor rules](AGENTS.md) · [Logs and input tracing](docs/DEBUGGING.md)

## Roadmap

Plans include a live Now Playing layout editor, offline album pinning and a gallery for sharing styles. The [roadmap](roadmap.md) tracks the work and how to test it.

## Licence and credits

The app and its Slint UI crates use **GPL-3.0-only**, the GPL option for Slint. The reusable Rust core libraries use **GPL-3.0-or-later**. [Full licence text](LICENSE)

Thanks to Symfonium for the inspiration, Slint for the native UI, Symphonia for audio decoding and the `material-colors` Rust port of Google’s Material Color Utilities. The [Lucide icon licence](crates/pp-ui/assets/icons/LICENSE) covers ISC and the MIT-licensed Feather designs. The bundled Google Fonts use the [SIL Open Font License 1.1](THIRD-PARTY-NOTICES.md).

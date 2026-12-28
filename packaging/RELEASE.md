# Release artifacts

| System | File |
| --- | --- |
| Linux | AppImage, DEB, RPM and binary tarball for x86_64 and aarch64 |
| Windows 10 and 11 | `patina-player-VERSION-windows-x86_64-setup.exe` |
| macOS 14.2 and later | `patina-player-VERSION-macos-universal.dmg` |
| Source | `patina-player-VERSION.tar.gz` |

## Linux

GitHub Actions builds and signs draft releases for x86_64 and aarch64. See the [maintainer release guide](../docs/RELEASING.md) for secret setup, tagging and publication.

Both Linux architectures build natively inside `packaging/Containerfile.release` on Ubuntu 24.04 with glibc 2.39 and PipeWire 1.0. Supported systems are Ubuntu 24.04+, Debian 13+, Fedora and Arch. Packages use the system audio and windowing libraries. The release script checks the executable's glibc requirements before packaging it.

## Local staging

Install Podman, the repository Rust toolchain, AppStream, cargo-deb, cargo-generate-rpm, RPM's `find-requires` and appimagetool on the matching architecture. Run `just release VERSION` in a release checkout. This updates local version metadata, builds the native Slint executable and stages signed files in `dist/VERSION/`. Set the Last.fm build variables in the calling environment if needed. The signer reads the key in `${XDG_CONFIG_HOME:-$HOME/.config}/patina-player-release/minisign.key` and verifies it against `packaging/minisign.pub`.

The AppImage, RPM and binary tarball use the architecture suffix `x86_64` or `aarch64`. Debian packages use `amd64` or `arm64`. The Debian payload and license are also available in `patina-player-bin-VERSION-ARCH.tar.gz`. The source archive is `patina-player-VERSION.tar.gz`. Each file and the SHA-256 manifest has a detached minisign signature.

The GitHub build jobs call `scripts/release.sh VERSION ARCH --stage-only`. The x86_64 job supplies the shared source archive and binary AUR recipe. After the install matrix succeeds, `scripts/release.py VERSION --sign-only --arch x86_64 --arch aarch64 --desktop` signs the combined payload.

AppStream uses the Home and Now Playing screenshots under `docs/screenshots/` on the default branch. Validation uses `--no-net` while the repository is private. Check that both images load without authentication once the repository is public.

Arch `pkgver` uses underscores for prereleases, for example `0.1.0_rc1`. The GitHub tag and release filenames retain the upstream hyphen.

## Windows

`scripts/package-windows.py` checks the program and runs Inno Setup 7 on `packaging/windows/patina-player.iss`. It stops if the program would open a console window or needs the Visual C++ runtime, and prints every DLL the program imports.

- **Processor:** the Rust target's default x86-64 instruction set. Do not set `target-cpu`.
- **Runtime:** the C runtime is linked in (`+crt-static`), so there is nothing else to install.
- **Oldest system:** build 10240, the first Windows 10. [Rust's MSVC target](https://doc.rust-lang.org/rustc/platform-support/windows-msvc.html) and [Slint](https://docs.slint.dev/latest/docs/slint/guide/platforms/desktop/) need Windows 10; CPAL needs Windows 8 and winit Windows 7. Runners only cover Windows Server 2025, so older Windows 10 builds are untested.
- **Refused:** 32-bit Windows, anything before Windows 10, and Windows 10 on ARM, with a message that says what is needed. Windows 11 on ARM can run x86_64 programs, so the installer allows it, but this is untested.

The installer's `AppId` is how Windows recognises an upgrade. Never change it.

## macOS

`scripts/package-macos.sh` joins the Apple silicon and Intel builds into one app and puts it in a disk image. The minimum version, 14.2, comes from CPAL and is set once in `packaging/macos/minimum-version.env`. Slint lists only Apple silicon among its supported Macs, so treat Intel as best effort.

`Info.plist` explains each permission macOS may ask for: the local network (music servers, Google Cast and Snapcast) and the Desktop, Documents, Downloads, removable and network folders (music folders).

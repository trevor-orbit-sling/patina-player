# Release artifacts

GitHub Actions builds and signs draft releases for x86_64 and aarch64. See the [maintainer release guide](../docs/RELEASING.md) for secret setup, tagging and publication.

Both architectures build natively inside `packaging/Containerfile.release` on Ubuntu 24.04 with glibc 2.39 and PipeWire 1.0. Supported systems are Ubuntu 24.04+, Debian 13+, Fedora and Arch. Packages use the system audio and windowing libraries. The release script checks the executable's glibc requirements before packaging it.

## Local staging

Install Podman, the repository Rust toolchain, AppStream, cargo-deb, cargo-generate-rpm, RPM's `find-requires` and appimagetool on the matching architecture. Run `just release VERSION` in a release checkout. This updates local version metadata, builds the native Slint executable and stages signed files in `dist/VERSION/`. Set the Last.fm build variables in the calling environment if needed. The signer reads the key in `${XDG_CONFIG_HOME:-$HOME/.config}/patina-player-release/minisign.key` and verifies it against `packaging/minisign.pub`.

The AppImage, RPM and binary tarball use the architecture suffix `x86_64` or `aarch64`. Debian packages use `amd64` or `arm64`. The Debian payload and license are also available in `patina-player-bin-VERSION-ARCH.tar.gz`. The source archive is `patina-player-VERSION.tar.gz`. Each file and the SHA-256 manifest has a detached minisign signature.

The GitHub build jobs call `scripts/release.sh VERSION ARCH --stage-only`. The x86_64 job supplies the shared source archive and binary AUR recipe. After the install matrix succeeds, `scripts/release.py VERSION --sign-only --arch x86_64 --arch aarch64` signs the combined payload.

AppStream uses the Home and Now Playing screenshots under `docs/screenshots/` on the default branch. Validation uses `--no-net` while the repository is private. Check that both images load without authentication once the repository is public.

Arch `pkgver` uses underscores for prereleases, for example `0.1.0_rc1`. The GitHub tag and release filenames retain the upstream hyphen.

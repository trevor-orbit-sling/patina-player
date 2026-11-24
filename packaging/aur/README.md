# Arch packages

These recipes are release candidates, not published AUR entries. Before a release, set `pkgver` and the source URL to actual immutable release artifacts, replace every `SKIP` with the SHA-256 from `updpkgsums`, regenerate `.SRCINFO` with `makepkg --printsrcinfo`, and build, install and run `namcap` on both packages. The binary recipe expects the x86-64 Tauri Debian bundle; confirm its filename and that it contains the GPL licence, desktop entry, AppStream metadata and icons. Source builds use the repository's rust-toolchain.toml via rustup and pnpm 10.33.4 and the frozen pnpm lockfile. Both recipes require network access for their build dependencies.

For a local source proof, create a `patina-player-<version>.tar.gz` archive with a top-level `patina-player-<version>` directory, and substitute a `file://` URL in a disposable copy of the recipe. Do not publish a local URL or `SKIP` checksum.

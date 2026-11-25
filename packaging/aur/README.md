# Arch packages

These recipes are release candidates, not published AUR entries. Before a release, set `pkgver` and the source URL to immutable release artifacts, replace every `SKIP` with the SHA-256 from `updpkgsums`, regenerate `.SRCINFO` with `makepkg --printsrcinfo`, and build, install and run `namcap` on both packages. The binary recipe consumes the native x86-64 Debian package; it installs the GPL licence, desktop entry, AppStream metadata and icon. The source recipe builds `patina-player-native` from the locked Slint sources and does not require Node, pnpm, WebKitGTK or Tauri. Both recipes require network access for source/build dependencies.

For a local source proof, create a `patina-player-<version>.tar.gz` archive with a top-level `patina-player-<version>` directory, and substitute a `file://` URL in a disposable copy of the recipe. Do not publish a local URL or `SKIP` checksum.

# Release artifacts

`just release VERSION` builds and stages the native Slint executable as an AppImage,
Debian package and RPM in `dist/VERSION/`. The AppImage contains the executable and
application data without WebKitGTK or Tauri runtime files. The source archive
is named `patina-player-VERSION.tar.gz`; the binary archive
`patina-player-bin-VERSION-x86_64.tar.gz` contains the installable Debian bundle
and is provided for downstream binary packagers. AppStream screenshots point at
the future GitHub release paths `screenshots/library.png` and
`screenshots/now-playing.png`; replace these placeholders with reviewed images
when those release images are ready. Validation uses AppStream's `--no-net`
mode because the future screenshot URLs do not exist before publication.

The release command never creates a tag, publishes a GitHub release, pushes, or
uploads. It prints the exact `gh release create` invocation for a maintainer to
run after review.

Arch `pkgver` cannot contain hyphens, so a prerelease such as `0.1.0-rc1` is
recorded in AUR metadata as `0.1.0_rc1`; the GitHub tag and artifact names retain
the upstream hyphenated version.

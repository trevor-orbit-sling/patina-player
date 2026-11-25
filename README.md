# Patina Player

A desktop music player for Subsonic and Navidrome servers, for Linux.
Part of the PATINA family. Inspired by [Symfonium](https://symfonium.app/), the Android player;
not affiliated with it.

Status: early development. See [roadmap.md](roadmap.md).

For a headless Rust-core memory probe, see [the probe instructions](crates/pp-audio/examples/README-ram-core.md).

Licence: GPL-3.0-only for the shipped application; reusable libraries are GPL-3.0-or-later.

Linux release binaries are built in Ubuntu 22.04 (glibc 2.35), so the bundled
executable requires glibc 2.35 or newer. This covers Ubuntu 22.04 and newer and
Debian 13; the AppImage still uses the host's system libraries for its native
windowing and font stack.

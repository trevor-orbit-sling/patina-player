# Mac and Windows releases

Trevor asked for this on 2026-12-28. It replaces the "Linux only" platform decision in `roadmap.md` and the
"Linux only" rule in `AGENTS.md` for this work. Every other rule in `AGENTS.md` still applies.

## User stories
- On Windows 10/11 (x86_64) I run an installer, open Patina, sign in to my server and hear music.
- On a Mac (Apple silicon and Intel) I open a `.dmg`, drag Patina to Applications and do the same.
- My media keys and the system "now playing" panel control Patina on both.
- On Linux nothing changes.

## Done condition
1. The workspace compiles, passes Clippy with `-D warnings` and passes its tests on Linux, Windows (MSVC) and macOS.
2. CI produces a Windows installer (`.exe`) and a macOS `.dmg`, installs or mounts each on its own system, starts
   the app and captures the first window.
3. Linux packages and behaviour are unchanged.
4. The release workflow adds both to the same draft release, checksums and minisign signatures.

## Proof method
- Local: `just quick <crate>` for each touched crate, one `just check` on the integrated branch.
- Local Windows type check in a container (`scripts/check-windows.sh`), if practical.
- GitHub Actions runs on Windows and macOS. **Pushing needs Trevor's approval; workers never push.**
- Sound, media keys and first-run warnings need a hands-on check on real machines. CI cannot prove them.

## Defaults
- Unsigned first builds unless Trevor chooses signing. Document SmartScreen and Gatekeeper steps honestly.
- `unsafe_code = "forbid"` stays. Use safe wrappers from maintained crates; dependencies must pass `cargo deny`.
- Platform code sits behind `cfg(target_os)` and target-specific dependencies. Prefer one public API with a
  module per system over `cfg` scattered through callers.
- A missing system feature returns a clear "not available" result. It must not panic or pretend to work.
- Omarchy, MPRIS, desktop portal and PipeWire stay Linux only.

## Ownership
| Slice | Branch | Owns |
|---|---|---|
| Audio and library | `mac-windows/audio` | `crates/pp-audio`, `crates/pp-library` |
| Desktop and app | `mac-windows/desktop` | `crates/pp-desktop`, `crates/pp-app`, `app-native` (not `build.rs`), `crates/pp-ui` if needed |
| Packaging and CI | `mac-windows/packaging` | `.github`, `scripts`, `packaging`, `docs`, `README.md`, `deny.toml`, `app-native/build.rs` and its build-dependencies |

`Cargo.lock` may change on every branch; Benchy resolves it when merging into `work/mac-windows`.

## Interfaces
```text
pp-audio:   DeviceOutput / DeviceSelection / OutputDevice keep their public API on every system.
            Linux -> PipeWire route watcher; Windows -> CPAL WASAPI; macOS -> CPAL CoreAudio.
            SystemDefault follows a change of default output on all three.
pp-desktop: Desktop::start / update / seeked / forward, choose_music_folder, desktop_settings,
            watch_desktop_settings keep one platform-neutral signature (no zbus types in the public API).
directories: Linux XDG paths unchanged; Windows %APPDATA% / %LOCALAPPDATA%;
            macOS ~/Library/Application Support, Caches, Logs. PATINA_CONFIG_DIR wins everywhere.
```

## Trevor's decisions (2026-12-28)
- Benchy may push `work/mac-windows` to the public repository so GitHub can build and test it. Tags, releases and
  merging to `main` are not covered by this approval.
- The first builds are an unsigned beta. Signing can follow later.
- Trevor tests on a Mac running macOS. A friend of his tests on a Windows PC. Until each has reported back, sound and
  media keys on that system stay unproven and the release notes must say so.
- Windows compatibility should be broad: Windows 10 and 11, any 64-bit Intel or AMD processor. No CPU features beyond
  baseline x86-64 without a runtime check, no separate Visual C++ runtime install, and a usable result (fallback or
  clear message) when the graphics driver has no suitable OpenGL. ARM Windows is out of scope for the first build.

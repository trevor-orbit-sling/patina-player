# N.18 Music folders on this computer

## Reproduce

Use a fresh debug build and an empty generated-music directory. The proof runs in a private Mutter session with a private PipeWire sink and D-Bus. The main run deliberately has no desktop file chooser. The second run provides a mock FileChooser service on that private bus.

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 just cargo build -p patina-player-native --bin patina-player-native
music_dir="$(mktemp -d /tmp/patina-local-n18.XXXXXX)"
uv run --no-project --with mutagen app-native/proof/local-folders/generate.py "$music_dir" 10000
PP_HEADLESS_SIZE=1744x921 PYTHONDONTWRITEBYTECODE=1 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/local-folders/exercise.py "$music_dir"
PP_HEADLESS_SIZE=1744x921 PYTHONDONTWRITEBYTECODE=1 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/local-folders/exercise.py "$music_dir" --mock-portal
```

The first run renames the pending fixture into a playable file to exercise inotify. Generate a fresh library before repeating that run. Add `--mixed` to the mock-portal command to check the source switcher with the repository's Navidrome fixture at `127.0.0.1:4533`.

## Results on Fedora

| Operation | Wall time | Scanner time | Files retagged | `uptime` load before → after (1, 5, 15 min) |
| --- | ---: | ---: | ---: | --- |
| First scan of 10,000 files | 5.019 s | 4.747 s | 10,000 | 3.11, 5.46, 7.57 → 3.50, 5.50, 7.57 |
| Unchanged manual rescan | 0.537 s | 0.185 s | 0 | 3.50, 5.50, 7.57 → 3.50, 5.50, 7.57 |

Wall time includes the pointer action and the SQLite observation. The mirror held 2,500 tracks each in FLAC, MP3, Opus and Ogg Vorbis. All 10,000 had cover IDs, using both embedded art and `folder.jpg`. The fixture included Unicode, missing album tags, long track names, embedded lyrics and sibling LRC files.

```text
music folder scan finished folder_id=1 checked=10000 retagged=10000 skipped=0 elapsed_ms=4747
music folder scan finished folder_id=1 checked=10000 retagged=0 skipped=0 elapsed_ms=185
music folder scan finished folder_id=1 checked=1 retagged=1 skipped=0 elapsed_ms=53
Watcher indexed and Jump played the added track without restarting (native PID 1828355)
Shuffle all started playback on the private PipeWire sink
Jump played the tagged FLAC directly. Sidecar lyrics, waveform, favourite, rating and play count verified.
OpenFile directory=true, multiple=false; returned the fixture URI
The native app accepted the file URI and indexed all 20 tracks.
Source switcher showed the loopback Navidrome account and This computer, and switched both ways.
```

## Native UI proof

| Check | Result | Evidence |
| --- | --- | --- |
| Fresh onboarding and native path fallback | Passed | [Onboarding](onboarding.png), no-portal private D-Bus run |
| Folder controls, status and shared library browsing | Passed | [Library settings](settings-library.png), [Albums](albums.png) |
| Watcher, Jump, Shuffle all, playback and listening state | Passed | [Local Now Playing](local-playback.png), private sink and SQLite assertions |
| Folder-mode portal request and file URI | Passed with mock | The private mock exercised the D-Bus protocol. A real desktop portal was outside the headless run. |
| Mixed server and folders | Passed | Both entries appeared in the source switcher and both switches completed. |
| Cancellation, Unicode FTS, retagging and ratings | Passed | `just quick pp-library`, `incrementally_reconciles_local_tracks_without_losing_listening_state` |
| Local cast refusal | Passed | `just quick pp-app`, `observes_new_files_and_rejects_local_casts_before_connecting` |

Local-file streaming to receivers is deferred. The proof uses the native compositor and its accessibility tree for Slint, so browser and phone checks do not apply.

## Repository checks

The `just quick` checks passed for `pp-library`, `pp-app`, `pp-audio`, `pp-desktop` and `patina-player-native`. The workspace check exited 0.

```text
just check
Rust tests and doctests: 156 passed, 0 failed, 13 ignored
advisories ok, bans ok, licenses ok, sources ok
svelte-check found 0 errors and 0 warnings
Wrote site to "build"
```

The fresh `just native-interactions` run reached Home and seeded the private Navidrome mirror. It timed out after a dark top-bar restart while the workspace build was running. The full replay from that populated profile exited 0, including the restart that timed out on the first run.

```text
just native-interactions --replay interaction-pp-headless-TlS0WK
PASS dark keyboard and pointer customisation, all seven items, Jump styles, reorder, real restart and reset
PASS server switcher, server editor and confirmation, settings tabs, toggles, style error and toast
PASS narrow long CJK lyrics and reduced-motion cue advance and exit
just native-interactions finished with exit 0
```

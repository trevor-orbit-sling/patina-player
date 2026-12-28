# pp-desktop

Desktop integration independent of the player and window shell. Callers see one API with no
platform types; one module per system implements it.

| | Linux | Windows 10 and 11 | macOS |
| --- | --- | --- | --- |
| Media keys, now playing | MPRIS | System Media Transport Controls | Now Playing |
| Folder chooser | Desktop portal | System dialog | System dialog |
| Light or dark, accent | Portal, followed live | `UISettings`, followed live | Compared every two seconds |
| One instance, forwarded commands | Private D-Bus name | Locked file and a loopback connection | Same as Windows |
| Track notifications | Yes | No (`TRACK_NOTIFICATIONS` is false) | No |

On Windows and macOS a missing media panel is logged and playback carries on. The commands
connection listens on 127.0.0.1 only and needs a random secret that is written beside the
profile. Windows N editions need the Media Feature Pack for the media panel.

The shell implements `PlayerControl` by sending intents to its player/UI event loop. Start
`Desktop` once with a complete `PlayerState`, retain it for the process lifetime, and call
`update` after state changes. Report positions and lengths in microseconds; call `seeked`
after a discontinuous position change. Supply an absolute cached cover path and a stable
`track_id` per track; on Linux it must be a valid D-Bus object path. Position should be refreshed by the player as it advances.
The control implementation should enqueue work and return promptly rather than block the
system's handler. Shuffle, repeat and volume commands are requests, not state changes; publish the accepted result.

On startup, the shell should parse `--play-pause`, `--next`, `--previous`, or `--show`, call
`forward` for an existing instance, and exit after successful forwarding. If there is no owner,
it may start the primary instance and apply that intent locally. `Desktop::start` claims the instance without
queueing (on Linux, the MPRIS and private `.Instance` D-Bus names); only one primary can own it.

`notify_track` replaces the previously returned notification ID and suppresses calls inside
the requested interval. Notifications are opt-in at the caller. `desktop_settings` returns
portal values, with `None` for unavailable values and a KWin configuration fallback for button
layout; `watch_desktop_settings` receives new snapshots on portal setting changes. The fallback
is re-read on portal changes, but direct KWin configuration file edits do not trigger a signal.
The receiver can be dropped to stop delivery; the watcher exits on the next portal change.
`config_dir`, `cache_dir`, `log_dir` and `report_dir` say where files belong on each system;
`PATINA_CONFIG_DIR` replaces them with one folder (Linux logs stay in the state directory).
`WindowState::save` and `load` provide persistence; applying position is the shell's responsibility and may be disallowed by the compositor.

On Linux, build and run `cargo run -p pp-desktop --example fake-player`. In a second terminal, run
`crates/pp-desktop/tests/proof.sh` after stopping the first fake player. The script needs
`playerctl`, `dbus-monitor`, and an active desktop notification service. It starts its own fake
player and exercises the real session bus.

`is_tiling_session` recognises Hyprland, sway, niri and river using the session
variables. Omarchy's active palette is read from `~/.config/omarchy/current/theme/colors.toml`;
`watch_omarchy` watches the parent recursively because upstream replaces the theme directory
when switching themes. The fixtures contain only the relevant fields from the upstream
[Omarchy themes](https://github.com/basecamp/omarchy/tree/master/themes); the switch procedure
is defined in [omarchy-theme-set](https://github.com/basecamp/omarchy/blob/master/bin/omarchy-theme-set).

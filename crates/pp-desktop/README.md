# pp-desktop

Linux D-Bus integration independent of the player and window shell.

The shell implements `PlayerControl` by sending intents to its player/UI event loop. Start
`Desktop` once with a complete `PlayerState`, retain it for the process lifetime, and call
`update` after state changes. Report positions and lengths in microseconds; call `seeked`
after a discontinuous position change. Supply an absolute cached cover path and a stable,
valid D-Bus object path per track. Position should be refreshed by the player as it advances.
The control implementation should enqueue work and return promptly rather than block the D-Bus
handler. MPRIS property setters are requests, not state changes; publish the accepted result.

On startup, the shell should parse `--play-pause`, `--next`, `--previous`, or `--show`, call
`forward` for an existing instance, and exit after successful forwarding. If there is no owner,
it may start the primary instance and apply that intent locally. `Desktop::start` claims the MPRIS and private `.Instance` D-Bus
names without queueing; only one primary can own them.

`notify_track` replaces the previously returned notification ID and suppresses calls inside
the requested interval. Notifications are opt-in at the caller. `desktop_settings` returns
portal values, with `None` for unavailable values and a KWin configuration fallback for button
layout; `watch_desktop_settings` receives new snapshots on portal setting changes. The fallback
is re-read on portal changes, but direct KWin configuration file edits do not trigger a signal.
The receiver can be dropped to stop delivery; the watcher exits on the next portal change.
`WindowState::config_path`, `save`, and `load` provide persistence; applying position is the
shell's responsibility and may be disallowed by the compositor.

Build and run `cargo run -p pp-desktop --example fake-player`. In a second terminal, run
`crates/pp-desktop/tests/proof.sh` after stopping the first fake player. The script needs
`playerctl`, `dbus-monitor`, and an active desktop notification service. It starts its own fake
player and exercises the real session bus.

`is_tiling_session` recognises Hyprland, sway, niri and river using the session
variables. Omarchy's active palette is read from `~/.config/omarchy/current/theme/colors.toml`;
`watch_omarchy` watches the parent recursively because upstream replaces the theme directory
when switching themes. The fixtures contain only the relevant fields from the upstream
[Omarchy themes](https://github.com/basecamp/omarchy/tree/master/themes); the switch procedure
is defined in [omarchy-theme-set](https://github.com/basecamp/omarchy/blob/master/bin/omarchy-theme-set).

# Debugging

Logs are written to stderr and `$XDG_STATE_HOME/patina-player/logs/` (or `~/.local/state/patina-player/logs/`). `just logs` follows the normal profile's current log. The current file and four older files rotate at 5 MiB each. Set `PATINA_LOG` to a tracing filter to change verbosity; debug builds default to `debug`, release builds to `info`.

`just dev` keeps configuration, cache and state in `target/dev-profile`. Sign in there to the local Navidrome at `http://127.0.0.1:4533` with the development credentials. `just dev-real` uses the normal profile. Debug builds enable WebKit's inspector; release builds do not enable Tauri's `devtools` feature.

A debug bundle is a ZIP containing `diagnostics.json` and available log files. Inspect it with `unzip -l bundle.zip` and `unzip -p bundle.zip diagnostics.json`. Review its contents before sharing: logs can contain sensitive information. When filing a bug, include the app version, steps to reproduce, expected and actual behaviour, and a reviewed bundle if useful.

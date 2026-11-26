# Debugging

Logs are written to stderr and `$XDG_STATE_HOME/patina-player/logs/` (or `~/.local/state/patina-player/logs/`). `just logs` follows the normal profile's current log. The current file and four older files rotate at 5 MiB each. Set `PATINA_LOG` to a tracing filter to change verbosity; debug builds default to `debug`, release builds to `info`.

`just dev` keeps configuration, cache and state in `target/dev-profile`. Sign in there to the local Navidrome at `http://127.0.0.1:4533` with the development credentials. `just dev-real` uses the normal profile. Debug builds enable WebKit's inspector; release builds do not enable Tauri's `devtools` feature.

A debug bundle is a ZIP containing `diagnostics.json` and available log files. Inspect it with `unzip -l bundle.zip` and `unzip -p bundle.zip diagnostics.json`. Review its contents before sharing: logs can contain sensitive information. When filing a bug, include the app version, steps to reproduce, expected and actual behaviour, and a reviewed bundle if useful.

## Record a missed click in the native app

1. Open **Settings → About** and switch on **Input tracing**. To trace from launch, start the native player with `PATINA_DEBUG_INPUT=1 patina-player-native`. Tracing is off on a normal launch.
2. Reproduce the problem. For live feedback, press **Ctrl+Shift+D** and select **Input**. On a release build, enable **Developer overlay** at the bottom of About first. The Input panel can start and stop tracing and shows the hit target, grab owner, focus, open overlays and last 20 events. **Show hit areas** outlines interactive bounds, including regions that may be hard to see.
3. Within two minutes, return to **Settings → About** and click **Record a bug**. The app displays the saved ZIP path under `~/.local/state/patina-player/bug-reports/` (or `$XDG_STATE_HOME/patina-player/bug-reports/`). The ZIP contains `input.log` and a screenshot of the Patina window at capture time. Leave tracing on until the ZIP is saved.
4. Open the ZIP and review both files, then attach that one ZIP with what you clicked, what happened and what you expected. The recording may show library names and other content already visible in the window. Trace lines record named keys and mark other keystrokes as `text key`. They omit typed values.

The normal rotated log also contains `input` entries. A fresh launch with `PATINA_DEBUG_INPUT=1` enables the `input` target even with a custom `PATINA_LOG` filter. When turning tracing on from About, include `input=info` if your filter would otherwise suppress it. If Patina is already running, use About in that instance.

Coordinates are logical pixels relative to the Patina window. The trace marks focus changes, pointer entry and exit, the first cursor position after entry, and changes in window size and scale. `accepted=true` means the widget reported delivery or the app observed an effect, such as scrolling or dismissing a popup. `accepted=unobserved` means the native input arrived without a corresponding widget acknowledgement. Subsequent motion is logged when the hit target changes. Turning tracing off discards the in-memory history.

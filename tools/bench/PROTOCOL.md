# Native bake-off control protocol

Every contender must accept a control socket path in `PP_BENCH_SOCKET`. The harness creates a
Unix domain stream socket at that path before launching the app. The app connects and exchanges
one UTF-8 JSON object per line. Commands are sequential; reply with `{"ok":true}` after the
requested UI state is visible, or `{"ok":false,"error":"..."}`. Unknown commands must fail
without terminating the app. `quit` acknowledges and exits cleanly.

Commands:

```json
{"command":"open-albums"}
{"command":"fling","duration_ms":10000}
{"command":"open-now-playing"}
{"command":"close-now-playing"}
{"command":"open-jump"}
{"command":"close-jump"}
{"command":"next-cover"}
{"command":"quit"}
```

`fling` starts scrolling the albums grid from top to bottom and back for the requested duration;
the harness samples memory and CPU during that interval. Open and
close commands should wait until the corresponding view is presented. `next-cover` changes the
current cover and reapplies its theme. The app should remain idle and connected when no command is
pending. The harness may also use the protocol's optional `{"command":"ping"}` and expects a
successful reply.

Tauri baseline adapter: `tools/bench/tauri_driver.py` drives the same operations through the
existing Tauri WebDriver proof interface, since adding a production control socket to the app
would change the baseline under measurement.

## Harness

Run from the repository root inside the existing proof compositor:

```sh
PP_HEADLESS_SIZE=1920x1200@180 app/proof/tools/headless.sh \
  uv run --with selenium python tools/bench/run.py --name tauri -- \
  python tools/bench/tauri_driver.py
```

Native spikes replace the final command with their executable. The harness writes one CSV, JSON
summary, and Markdown summary per `--name` under `bench-results/`. PSS is the summed `smaps_rollup`
PSS across the launched process tree; CPU is sampled from `/proc/<pid>/stat`; system load is recorded
for each sample. Load eligibility is strict: every reported aggregate must have max load below 8.
The harness reports the compositor mode requested by its `PP_HEADLESS_SIZE` launch argument in the
run notes. WebKitGTK does not expose compositor present timestamps to this harness, so its frame
pacing is reported as unavailable; toolkit spikes should report native present timing when exposed.

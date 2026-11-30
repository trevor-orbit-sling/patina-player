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

## Harness

Run `tools/bench/run.py` inside `tools/proof/headless.sh` with a compatible executable.
The harness writes CSV, JSON and Markdown summaries under `bench-results/`. PSS and CPU
are sampled across the launched process tree; reported aggregates require load below 8.

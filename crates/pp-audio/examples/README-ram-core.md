# Rust core memory probe

`ram_core` is a diagnostic example, not the full player. It opens a **copy** of the local dev
mirror (at least 100,000 tracks), browses albums, starts a Tokio runtime, then streams a local
Navidrome sine fixture to a private PipeWire sink with spectrum analysis. The 60-second idle and
playing samples include main-process PSS, proportional swap, thread count, SQLite file descriptors,
Rust live allocation bytes and one-minute system load. Rust allocation counts exclude native
allocations; SQLite file descriptors are not connection counts. There is no UI or cover workload.

Run from the repository root after starting the local dev Navidrome at `127.0.0.1:4533`. Put a
copy of its synced `library.sqlite` inside the worktree and set `PP_CORE_DB` to that copy; never
point this tool at a real profile. All other test state stays under `target/ram-core`:

```sh
cargo build -p pp-audio --example ram_core --features ram-instrumentation
mkdir -p target/ram-core/{data,config,cache,state}
export PP_CORE_DB="$PWD/path/to/worktree-local/library.sqlite"
export PP_CORE_CACHE="$PWD/target/ram-core/cache"
export XDG_DATA_HOME="$PWD/target/ram-core/data"
export XDG_CONFIG_HOME="$PWD/target/ram-core/config"
export XDG_CACHE_HOME="$PWD/target/ram-core/cache"
export XDG_STATE_HOME="$PWD/target/ram-core/state"
PP_HEADLESS_AUDIO=1 app/proof/tools/headless.sh bash -c \
  'target/debug/examples/ram_core > target/ram-core/samples.csv 2> target/ram-core/probe.log'
python app/proof/tools/ram_core_summary.py target/ram-core/samples.csv
```

Start only when load is below 8; the summary excludes samples taken at load 8 or higher. The
instrumented allocator is enabled only in debug builds with `ram-instrumentation`; its counters
have overhead and are not comparable to release PSS. Set `PP_CORE_SECONDS` to change each phase's
duration. The probe uses only the explicitly selected private sink and the fixed dev-server URL.

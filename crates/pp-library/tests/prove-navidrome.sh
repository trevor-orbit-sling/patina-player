#!/usr/bin/env bash
# From workspace root, export PATINA_DEV_PASSWORD for the local dev account.
# The integration test temporarily stars 10 unstarred fixture albums and restores them.
set -euo pipefail
: "${PATINA_DEV_PASSWORD:?set the local Navidrome fixture password}"
proof="$(mktemp -d "${TMPDIR:-/tmp}/patina-library-proof.XXXXXXXX")"
echo "Proof directory $proof"
export PATINA_PROOF_DB="$proof/library.sqlite"
export XDG_CONFIG_HOME="$proof/config" XDG_STATE_HOME="$proof/state"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_STATE_HOME"
cargo test --locked -p pp-subsonic --test connection -- --include-ignored --nocapture >"$proof/connection.log" 2>&1
cargo test --locked -p pp-library --test navidrome -- --ignored --nocapture >"$proof/sync.log" 2>&1
cargo test --locked -p pp-library --test jump_latency -- --ignored --nocapture >"$proof/jump.log" 2>&1
# Print only filenames, including when checking SQLite pages and binary logs.
set +e
grep -arFl -f /dev/stdin -- "$proof" crates/pp-library crates/pp-subsonic <<<"$PATINA_DEV_PASSWORD"
result=$?
set -e
test "$result" = 1
echo "Credential grep: zero matching files in proof data, config, state, logs and owned sources"
grep -hE 'server Some|^full |^incremental |^audit |^200 queries|^test result:' "$proof/"*.log

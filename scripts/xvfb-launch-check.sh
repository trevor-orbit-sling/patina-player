#!/usr/bin/env bash
set -euo pipefail

name="${1:?proof name required}"
log="/tmp/patina-player-${name}.log"
proof_xdg="$(mktemp -d "/tmp/patina-player-xdg.XXXXXX")"
mkdir -p "$proof_xdg"/{config,cache,state,data}
export XDG_CONFIG_HOME="$proof_xdg/config"
export XDG_CACHE_HOME="$proof_xdg/cache"
export XDG_STATE_HOME="$proof_xdg/state"
export XDG_DATA_HOME="$proof_xdg/data"
export PATINA_CONFIG_DIR="$XDG_CONFIG_HOME/patina-player"
patina-player-native >"$log" 2>&1 &
app_pid=$!
cleanup() {
  kill "$app_pid" 2>/dev/null || true
  wait "$app_pid" 2>/dev/null || true
  rm -rf -- "$proof_xdg"
}
trap cleanup EXIT

for _ in $(seq 1 120); do
  if ! kill -0 "$app_pid" 2>/dev/null; then
    cat "$log"
    echo "patina-player-native exited before creating a window" >&2
    exit 1
  fi
  if xwininfo -root -tree 2>/dev/null | grep -Fq "Patina Player"; then
    sleep 1
    xwd -root -silent -out "/proof/${name}-first-frame.xwd"
    echo "Patina Player window mapped and captured: ${name}-first-frame.xwd"
    exit 0
  fi
  sleep 0.2
done

cat "$log"
echo "patina-player-native window did not map under Xvfb" >&2
exit 1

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
capture="/proof/${name}-first-frame.xwd"
# xvfb-run can return before the X server accepts clients on slow runners.
for _ in $(seq 1 100); do
  xwininfo -root >/dev/null 2>&1 && break
  sleep 0.2
done
patina-player-native >"$log" 2>&1 &
app_pid=$!
trap '
  kill "$app_pid" 2>/dev/null || true
  wait "$app_pid" 2>/dev/null || true
  rm -rf -- "$proof_xdg"
' EXIT

# XWD stores a big-endian header length and a count of 12-byte colormap
# records before its pixels. Ignore that metadata and each XRGB pixel's
# padding byte: both can change when X11 maps a still-black window.
has_painted_pixels() {
  local header colors
  header=$(od -An --endian=big -tu4 -N4 "$capture")
  colors=$(od -An --endian=big -tu4 -j76 -N4 "$capture")
  od -An -tx4 -w4 -j "$((header + 12 * colors))" "$capture" |
    awk 'length($1) == 8 { rgb[substr($1, 3)] = 1 } END { exit (length(rgb) < 3) }'
}

for _ in $(seq 1 120); do
  if ! kill -0 "$app_pid" 2>/dev/null; then
    cat "$log"
    echo "patina-player-native exited before creating a window" >&2
    exit 1
  fi
  if xwininfo -root -tree 2>/dev/null | grep -Fq "Patina Player"; then
    xwd -root -silent -out "$capture"
    if has_painted_pixels; then
      echo "Patina Player window mapped and painted: ${name}-first-frame.xwd"
      exit 0
    fi
  fi
  sleep 0.2
done

cat "$log"
echo "patina-player-native window did not paint under Xvfb" >&2
exit 1

#!/usr/bin/env bash
# Run a command inside a private, headless GNOME compositor (Mutter), so proof runs never put a
# window on the real desktop. Own runtime dir, own session bus, own Wayland socket; DISPLAY is
# unset and GDK is pinned to Wayland so nothing can fall back to the live session.
#
# Usage: app/proof/tools/headless.sh <command...>     e.g. headless.sh uv run --with selenium python app/proof/tools/appearance.py
set -euo pipefail
run_dir="$(mktemp -d /tmp/pp-headless-XXXXXX)"
chmod 700 "$run_dir"
export PP_HEADLESS_SIZE="${PP_HEADLESS_SIZE:-1920x1200}"
exec env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$run_dir" GDK_BACKEND=wayland PP_HEADLESS=1 \
  dbus-run-session -- bash -c '
    mutter --headless --wayland --no-x11 --virtual-monitor "$PP_HEADLESS_SIZE" --wayland-display pp-proof >"$XDG_RUNTIME_DIR/mutter.log" 2>&1 &
    mutter_pid=$!
    # NEVER delete the runtime dir. The private session bus starts xdg-document-portal, which mounts
    # the user's real documents at $XDG_RUNTIME_DIR/doc; a recursive delete goes through that mount
    # and removes the real files. Only stop the compositor; the empty temp dir is left behind.
    trap "kill $mutter_pid 2>/dev/null" EXIT
    for _ in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/pp-proof" ] && break; sleep 0.1; done
    [ -S "$XDG_RUNTIME_DIR/pp-proof" ] || { echo "headless mutter did not start"; cat "$XDG_RUNTIME_DIR/mutter.log"; exit 1; }
    export WAYLAND_DISPLAY=pp-proof
    "$@"
  ' headless "$@"

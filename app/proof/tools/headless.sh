#!/usr/bin/env bash
# Run a command inside a private, headless GNOME compositor (Mutter), so proof runs never put a
# window on the real desktop and never touch its session, portals or screenshots.
#
# Safety rules this script keeps (see AGENTS.md):
#   - It deletes nothing. The private runtime dir is left in place after every run.
#   - The private session bus has no service directories (headless-dbus.conf), so the document
#     portal, gvfs and other FUSE services cannot start. GTK is told not to use portals or gvfs.
#   - Before and after the run it prints the FUSE mounts and fails if any sits under the runtime
#     dir (after unmounting it), instead of carrying on.
#   - DISPLAY is unset and GDK is pinned to Wayland, so nothing can fall back to the live session.
#
# Usage: app/proof/tools/headless.sh <command...>
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
run_dir="$(mktemp -d /tmp/pp-headless-XXXXXX)"
chmod 700 "$run_dir"
export PP_HEADLESS_SIZE="${PP_HEADLESS_SIZE:-1920x1200}"

check_mounts() {
  echo "[headless] $1: findmnt -t fuse,fuse.portal -o TARGET,SOURCE"
  findmnt -t fuse,fuse.portal -o TARGET,SOURCE | sed 's/^/[headless]   /'
  local under
  under="$(findmnt -rn -o TARGET | grep -F "$run_dir" || true)"
  if [ -n "$under" ]; then
    echo "[headless] STOP: something is mounted under $run_dir:"; echo "$under"
    while read -r target; do fusermount -u "$target" || true; done <<<"$under"
    return 1
  fi
  echo "[headless] $1: nothing is mounted under $run_dir"
}

check_mounts before || exit 90
env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR="$run_dir" GDK_BACKEND=wayland PP_HEADLESS=1 \
  GTK_USE_PORTAL=0 GIO_USE_VFS=local NO_AT_BRIDGE=1 GSETTINGS_BACKEND=memory \
  dbus-run-session --config-file="$here/headless-dbus.conf" -- bash -c '
    mutter --headless --wayland --no-x11 --virtual-monitor "$PP_HEADLESS_SIZE" --wayland-display pp-proof >"$XDG_RUNTIME_DIR/mutter.log" 2>&1 &
    mutter_pid=$!
    trap "kill $mutter_pid 2>/dev/null" EXIT
    for _ in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/pp-proof" ] && break; sleep 0.1; done
    [ -S "$XDG_RUNTIME_DIR/pp-proof" ] || { echo "headless mutter did not start"; cat "$XDG_RUNTIME_DIR/mutter.log"; exit 1; }
    export WAYLAND_DISPLAY=pp-proof
    "$@"
  ' headless "$@"
status=$?
check_mounts after || exit 91
echo "[headless] runtime dir left in place: $run_dir"
exit $status

#!/usr/bin/env bash
# Run a command inside a private, headless GNOME compositor (Mutter), so proof runs never put a
# window on the real desktop and never touch its session, portals or screenshots.
#
# Safety rules this script keeps (see AGENTS.md):
#   - It unlinks only the proof's audio socket symlink. The private runtime dir is left in place.
#   - The private session bus has no service directories (headless-dbus.conf), so the document
#     portal, gvfs and other FUSE services cannot start. GTK is told not to use portals or gvfs.
#   - Before and after the run it prints the FUSE mounts and fails if any sits under the runtime
#     dir (after unmounting it), instead of carrying on.
#   - DISPLAY is unset and GDK is pinned to the private Wayland socket.
#   - Data, config, cache and state are private before any process (including a keyring) starts.
#
# Set PP_HEADLESS_AUDIO=1 to borrow only the host PipeWire socket and create a private proof sink.
# The command must select PP_PROOF_SINK explicitly. The host's default device is left alone.
# Usage: app/proof/tools/headless.sh <command...>
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
run_dir="$(mktemp -d /tmp/pp-headless-XXXXXX)" || exit 90
chmod 700 "$run_dir" || exit 90
mkdir -p "$run_dir"/xdg/{data,config,cache,state} || exit 90
dev_music="${PP_DEV_MUSIC_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/patina-player-dev/music}"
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
audio_env=()
if [[ ${PP_HEADLESS_AUDIO:-0} == 1 ]]; then
  host_runtime="${XDG_RUNTIME_DIR:?missing host runtime}"
  host_pipewire="${PIPEWIRE_RUNTIME_DIR:-$host_runtime}/pipewire-0"
  host_pulse="unix:$host_runtime/pulse/native"
  [[ -S "$host_pipewire" && -S "${host_pulse#unix:}" ]] || { echo "[headless] host audio sockets unavailable"; exit 92; }
  sink="pp_proof_${run_dir##*-}"
  ln -s -- "$host_pipewire" "$run_dir/pipewire-0" || exit 92
  audio_env=(PIPEWIRE_RUNTIME_DIR="$run_dir" PIPEWIRE_REMOTE=pipewire-0 PP_PROOF_SINK="$sink")
  audio_module=
  default_sink="$(PULSE_SERVER="$host_pulse" pactl get-default-sink)" || exit 92
  unload_audio() {
    if [[ -n "$audio_module" ]]; then
      PULSE_SERVER="$host_pulse" pactl unload-module "$audio_module" || return
      echo "[headless] unloaded proof sink $sink (module $audio_module)"
      audio_module=
    fi
  }
  trap 'unload_audio; unlink "$run_dir/pipewire-0"' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  audio_module="$(PULSE_SERVER="$host_pulse" pactl load-module module-null-sink \
    sink_name="$sink" sink_properties="node.description=$sink priority.session=1")" || exit 92
  echo "[headless] created proof sink $sink (module $audio_module); host default: $default_sink"
fi
env -u DISPLAY -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u DBUS_SESSION_BUS_ADDRESS -u DBUS_SESSION_BUS_PID \
  -u DBUS_SESSION_BUS_WINDOWID -u XAUTHORITY -u SESSION_MANAGER -u XDG_ACTIVATION_TOKEN -u DESKTOP_STARTUP_ID \
  -u PIPEWIRE_RUNTIME_DIR -u PIPEWIRE_REMOTE -u PULSE_SERVER -u PP_PROOF_SINK -u PATINA_LOG_THEME \
  "${audio_env[@]}" XDG_RUNTIME_DIR="$run_dir" XDG_DATA_HOME="$run_dir/xdg/data" \
  XDG_CONFIG_HOME="$run_dir/xdg/config" XDG_CACHE_HOME="$run_dir/xdg/cache" XDG_STATE_HOME="$run_dir/xdg/state" \
  XDG_CONFIG_DIRS=/etc/xdg XDG_DATA_DIRS=/usr/local/share:/usr/share PATINA_CONFIG_DIR="$run_dir/xdg/config/patina-player" \
  PP_DEV_MUSIC_DIR="$dev_music" GDK_BACKEND=wayland PP_HEADLESS=1 UV_CACHE_DIR="${UV_CACHE_DIR:-$HOME/.cache/uv}" \
  GTK_USE_PORTAL=0 GIO_USE_VFS=local NO_AT_BRIDGE=1 GSETTINGS_BACKEND=memory OO7_PAM_SOCKET="$run_dir/oo7-pam.sock" \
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
if [[ ${PP_HEADLESS_AUDIO:-0} == 1 ]]; then
  unload_audio || status=92
  echo "[headless] host default after proof: $(PULSE_SERVER="$host_pulse" pactl get-default-sink)"
fi
check_mounts after || exit 91
echo "[headless] runtime dir left in place: $run_dir"
exit $status

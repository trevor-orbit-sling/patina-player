#!/usr/bin/env bash
# Run the given command against a private PipeWire/Pulse server with no hardware.
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../.." && pwd)
mkdir -p "$root/target/tmp"
export TMPDIR="$root/target/tmp"

if [[ ${PP_AUDIO_PRIVATE_PIPEWIRE:-} != 1 ]]; then
    exec dbus-run-session -- env PP_AUDIO_PRIVATE_PIPEWIRE=1 bash "$0" "$@"
fi

runtime=$(mktemp -d "$root/target/pp-pw.XXXXXX")
daemons=()
cleanup() {
    if [[ ${#daemons[@]} -gt 0 ]]; then
        kill "${daemons[@]}" 2>/dev/null || true
        wait "${daemons[@]}" 2>/dev/null || true
    fi
    rm -f -- "$runtime/pipewire-0" "$runtime/pipewire-0.lock" \
        "$runtime/pipewire-0-manager" "$runtime/pipewire-0-manager.lock" \
        "$runtime/pulse/native" "$runtime/pid" "$runtime/pulse/pid" \
        "$runtime/pipewire.log" "$runtime/wireplumber.log" "$runtime/pulse.log" \
        "$runtime/config/wireplumber/wireplumber.conf.d/99-pp-audio-test.conf" \
        "$runtime/state/wireplumber/default-nodes" "$runtime/state/wireplumber/default-profile" \
        "$runtime/state/wireplumber/default-routes" "$runtime/state/wireplumber/stream-properties" \
        "$runtime/state/wireplumber/settings" "$runtime/config/pulse/cookie"
    rmdir -- "$runtime/pulse" "$runtime/config/pulse" \
        "$runtime/config/wireplumber/wireplumber.conf.d" "$runtime/config/wireplumber" \
        "$runtime/config" "$runtime/state/wireplumber" "$runtime/state" "$runtime" \
        2>/dev/null || true
}
trap cleanup EXIT
export XDG_RUNTIME_DIR="$runtime"
export PIPEWIRE_RUNTIME_DIR="$runtime"
export PIPEWIRE_REMOTE=pipewire-0
export PULSE_SERVER="unix:$runtime/pulse/native"
export XDG_STATE_HOME="$runtime/state"
export XDG_CONFIG_HOME="$runtime/config"
export GIO_USE_VFS=local
mkdir -p "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d"
cat > "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d/99-pp-audio-test.conf" <<'CONFIG'
wireplumber.profiles = {
  main = {
    monitor.alsa = disabled
    monitor.alsa-midi = disabled
    monitor.bluez = disabled
    monitor.bluez-midi = disabled
    monitor.v4l2 = disabled
    monitor.libcamera = disabled
  }
}
CONFIG

pipewire >"$runtime/pipewire.log" 2>&1 &
daemons+=("$!")
for ((i=0; i<100; i++)); do
    if [[ -S "$runtime/pipewire-0" ]]; then break; fi
    sleep 0.02
done
wireplumber >"$runtime/wireplumber.log" 2>&1 &
daemons+=("$!")
pipewire-pulse >"$runtime/pulse.log" 2>&1 &
daemons+=("$!")
for ((i=0; i<100; i++)); do
    if pactl info >/dev/null 2>&1; then break; fi
    sleep 0.02
done
if ! pactl info >/dev/null 2>&1; then
    cat "$runtime/"*.log >&2
    exit 1
fi

# Leave enough scheduling margin for sample-exact capture on a busy development host.
pw-metadata -n settings 0 clock.force-quantum 1024 >/dev/null

if (( $# == 0 )); then
    cargo test -p pp-audio --test playback pipewire:: -- --ignored --nocapture --test-threads=1
else
    "$@"
fi

#!/usr/bin/env bash
set -euo pipefail
root="$(git rev-parse --show-toplevel)"
cd "$root"
image=ghcr.io/music-assistant/server:2.10.12
speaker_image=localhost/patina-sendspin-proof-player:9.1.0
name="patina-sendspin-ma-21012-$$"
mkdir -p target
proof_dir="$(mktemp -d "$root/target/sendspin-ma-21012.XXXXXX")"
mkdir -m 700 "$proof_dir/data" "$proof_dir/exchange"
server="$name-server"
speaker="$name-speaker"
source="$name-source"

cleanup() {
    podman logs "$server" >"$proof_dir/server.log" 2>&1 || true
    podman logs "$speaker" >"$proof_dir/speaker.log" 2>&1 || true
    podman logs "$source" >"$proof_dir/source.log" 2>&1 || true
    podman pod rm --force "$name" >/dev/null 2>&1 || true
    podman network rm "$name" >/dev/null 2>&1 || true
    rm -f "$proof_dir/exchange/code" "$proof_dir/exchange/identity"*
    printf 'Private proof output %s\n' "$proof_dir"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 just cargo build -p pp-cast --example sendspin_proof
podman image exists "$image" || podman pull "$image"
podman image exists "$speaker_image" || podman build -t "$speaker_image" -f proofs/sendspin/Dockerfile.player proofs/sendspin
# An internal bridge has no default route. Use the server's explicit-interface
# discovery setting so Zeroconf can initialize inside the pod.
printf '%s\n' '{"core":{"discovery":{"values":{"zeroconf_interfaces":"all"}}}}' >"$proof_dir/data/settings.json"
podman network create --internal "$name" >/dev/null
podman pod create --name "$name" --network "$name" >/dev/null
podman run --detach --pod "$name" --name "$server" \
    --volume "$proof_dir/data:/data:z" --volume "$proof_dir/exchange:/proof/exchange:ro,z" "$image" >/dev/null

ready=0
for _ in $(seq 1 50); do
    if podman exec "$server" python -c \
        'import socket; socket.create_connection(("127.0.0.1", 8927), 1).close()' >/dev/null 2>&1; then
        ready=1
        break
    fi
    sleep 0.5
done
test "$ready" -eq 1

podman run --detach --pod "$name" --name "$speaker" "$speaker_image" \
    sendspin daemon --url ws://127.0.0.1:8927/sendspin --name 'Patina Reference Player' \
    --audio-device default --disable-mpris --hardware-volume false >/dev/null
podman run --detach --pod "$name" --name "$source" \
    --env PP_SENDSPIN_PROOF_ADDRESS=127.0.0.1:8927 --env PP_SENDSPIN_APPROVAL_DELAY=0 \
    --env PATINA_SENDSPIN_IDENTITY=/proof/exchange/identity \
    --env PP_SENDSPIN_PROOF_RECONNECT=1 --env PP_SENDSPIN_PROOF_CODE_FILE=/proof/exchange/code \
    --volume "$root/target/debug/examples/sendspin_proof:/proof/sendspin_proof:ro,Z" \
    --volume "$proof_dir/exchange:/proof/exchange:rw,z" \
    registry.fedoraproject.org/fedora:45 /proof/sendspin_proof >/dev/null

podman exec -i "$server" python -u - < proofs/sendspin/ma-2.10.12.py | tee "$proof_dir/ma-flow.log"
test "$(podman wait "$source")" -eq 0
podman logs "$source" 2>&1 | tee "$proof_dir/source.log"
podman logs "$speaker" >"$proof_dir/speaker.log" 2>&1
grep -q 'proof complete: 288000 frames, 48000 Hz stereo i16' "$proof_dir/source.log"
test "$(grep -c 'Sendspin token pairing complete' "$proof_dir/source.log")" -eq 1
grep -q 'Sendspin paired connection authenticated' "$proof_dir/source.log"
grep -q 'remembered identity recovered the source role' "$proof_dir/source.log"
grep -q 'Sendspin source stream started' "$proof_dir/source.log"
grep -q 'Sendspin source stream stopped' "$proof_dir/source.log"
grep -q 'Stream STARTED' "$proof_dir/speaker.log"
printf '%s\n' 'Reference player opened the stream from Music Assistant.'

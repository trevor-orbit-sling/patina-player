#!/usr/bin/env bash
set -euo pipefail

root="$(git rev-parse --show-toplevel)"
logs="$root/proofs/sendspin/logs"
mkdir -p "$root/target"
tmpdir="$(mktemp -d "$root/target/sendspin-proof.XXXXXX")"
run_id="$(date +%s)-$$"
approval_delay="${PP_SENDSPIN_APPROVAL_DELAY:-180}"
network="patina-sendspin-proof-net-$run_id"
pod="patina-sendspin-proof-pod-$run_id"
server_container="patina-sendspin-reference-server-$run_id"
player_container="patina-sendspin-reference-player-$run_id"
client_container="patina-sendspin-rust-client-$run_id"

mkdir -p "$logs" "$tmpdir/state"
chmod 700 "$tmpdir/state"
head -c 32 /dev/urandom >"$tmpdir/state/identity"
chmod 600 "$tmpdir/state/identity"

cleanup() {
    podman logs "$server_container" >"$logs/server.log" 2>&1 || true
    podman logs "$player_container" >"$logs/player.log" 2>&1 || true
    podman logs "$client_container" >"$logs/client.log" 2>&1 || true
    podman pod rm --force "$pod" >/dev/null 2>&1 || true
    podman network rm "$network" >/dev/null 2>&1 || true
    rm -rf -- "$tmpdir"
}
trap cleanup EXIT INT TERM

rm -f "$logs/client.log" "$logs/server.log" "$logs/player.log"
podman network create --internal "$network"
podman build -t localhost/patina-sendspin-proof-server:11.0.0 -f "$root/proofs/sendspin/Dockerfile.server" "$root/proofs/sendspin"
podman build -t localhost/patina-sendspin-proof-player:9.1.0 -f "$root/proofs/sendspin/Dockerfile.player" "$root/proofs/sendspin"
podman pod create --name "$pod" --network "$network"
podman run --detach --pod "$pod" --name "$server_container" \
    --env PP_SENDSPIN_APPROVAL_DELAY="$approval_delay" \
    --env PP_SENDSPIN_PAIRING="${PP_SENDSPIN_PAIRING:-0}" \
    --volume "$tmpdir/state:/proof/state:ro,z" \
    localhost/patina-sendspin-proof-server:11.0.0
podman run --detach --pod "$pod" --name "$player_container" localhost/patina-sendspin-proof-player:9.1.0

if [ "${PATINA_SENDSPIN_SKIP_BUILD:-0}" = 1 ]; then
    test -x "$root/target/debug/examples/sendspin_proof"
else
    just cargo build -p pp-cast --example sendspin_proof
fi
sleep 3
set +e
podman run --pod "$pod" --name "$client_container" \
    --volume "$root/target/debug/examples/sendspin_proof:/proof/sendspin_proof:ro,Z" \
    --volume "$tmpdir/state:/proof/state:rw,z" \
    --env PP_SENDSPIN_APPROVAL_DELAY="$approval_delay" \
    --env PATINA_SENDSPIN_IDENTITY=/proof/state/identity \
    registry.fedoraproject.org/fedora:45 /proof/sendspin_proof
status=$?
set -e
podman logs "$client_container" >"$logs/client.log" 2>&1 || true

if [ "$status" -ne 0 ]; then
    cat "$logs/client.log"
    exit "$status"
fi

podman logs "$server_container" >"$logs/server.log" 2>&1
podman logs "$player_container" >"$logs/player.log" 2>&1

grep -q 'proof complete: 288000 frames, 48000 Hz stereo i16' "$logs/client.log"
grep -q 'PCM delivered to aiosendspin' "$logs/server.log"
grep -q 'REFERENCE player role is active: True' "$logs/server.log"
grep -q 'Stream STARTED' "$logs/player.log"

grep -q "approved source after $approval_delay seconds on its original connection" "$logs/server.log"
test "$(grep -c 'Patina connection #' "$logs/server.log")" -eq 1

if [ "${PP_SENDSPIN_PAIRING:-0}" = 1 ]; then
    grep -q "paired Patina on its open socket" "$logs/server.log"
fi

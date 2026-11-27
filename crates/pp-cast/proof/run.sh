#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
proof_dir="$PWD/crates/pp-cast/proof"
output_dir="$PWD/target/snapcast-proof"
mkdir -p "$output_dir"
pod="patina-snap-proof-$$"
server="$pod-server"
client="$pod-client"
cleanup() {
  if [[ -n "${driver_pid:-}" ]]; then kill "$driver_pid" 2>/dev/null || true; wait "$driver_pid" 2>/dev/null || true; fi
  podman logs "$server" > "$output_dir/snapserver.log" 2>&1 || true
  podman logs "$client" > "$output_dir/snapclient.log" 2>&1 || true
  podman pod rm -f "$pod" >/dev/null 2>&1 || true
}
trap cleanup EXIT
podman build -t localhost/patina-snapcast-proof:task -f "$proof_dir/Containerfile" "$proof_dir"
XDG_RUNTIME_DIR=/run/user/1000 just cargo build -p pp-cast --example snapcast_proof
podman pod create --name "$pod" -p 127.0.0.1:23905:1705 -p 127.0.0.1:23953:4953 >/dev/null
podman run -d --name "$server" --pod "$pod" -v "$proof_dir/snapserver.conf:/tmp/proof.conf:ro,Z" --entrypoint snapserver localhost/patina-snapcast-proof:task -c /tmp/proof.conf >/dev/null
podman run -d --name "$client" --pod "$pod" --entrypoint snapclient localhost/patina-snapcast-proof:task --host 127.0.0.1 --port 1704 --hostID patina-proof --player file:filename=/tmp/capture.raw,mode=w --logsink stdout >/dev/null
for _ in $(seq 1 60); do
  if python3 - <<'PY'
import json, socket
try:
    with socket.create_connection(('127.0.0.1',23905), timeout=.3) as s:
        s.sendall(b'{"id":1,"jsonrpc":"2.0","method":"Server.GetStatus"}\n')
        result=json.loads(s.makefile().readline())['result']
        assert any(c.get('connected') for g in result['server']['groups'] for c in g['clients'])
except Exception:
    raise SystemExit(1)
PY
  then break; fi
  sleep 0.5
done
for file in ready down lost up; do rm -f "$output_dir/$file"; done
PATINA_SNAPCAST_SERVER=127.0.0.1:23905 PATINA_SNAPCAST_SOURCE=127.0.0.1:23953 PATINA_SNAPCAST_STREAM=Patina PATINA_PROOF_SYNC="$output_dir" target/debug/examples/snapcast_proof > "$output_dir/driver.log" 2>&1 &
driver_pid=$!
wait_file() {
  for _ in $(seq 1 300); do
    [[ -f "$output_dir/$1" ]] && return 0
    if ! kill -0 "$driver_pid" 2>/dev/null; then cat "$output_dir/driver.log"; return 1; fi
    sleep 0.1
  done
  echo "Timed out waiting for $1" >&2; return 1
}
wait_file ready
podman cp "$client:/tmp/capture.raw" "$output_dir/capture.raw"
podman stop "$server" >/dev/null
touch "$output_dir/down"
wait_file lost
podman start "$server" >/dev/null
sleep 2
touch "$output_dir/up"
wait "$driver_pid"
driver_pid=
cat "$output_dir/driver.log"
podman cp "$client:/tmp/capture.raw" "$output_dir/recovered.raw"
python3 - "$output_dir/capture.raw" <<'PY'
import pathlib, sys
raw = pathlib.Path(sys.argv[1]).read_bytes()
assert len(raw) > 100_000, f'capture too short: {len(raw)} bytes'
assert sum(x != 0 for x in raw) > 50_000, 'capture did not contain audible PCM'
import array, math
samples = array.array('h'); samples.frombytes(raw)
if sys.byteorder != 'little': samples.byteswap()
left = samples[::2]
frequencies = (440, 660, 880, 1100)
seen = {}
for start in range(0, len(left) - 48000, 48000):
    block = left[start:start + 48000]
    strengths = []
    for hz in frequencies:
        coefficient = 2 * math.cos(2 * math.pi * hz / 48000)
        previous = previous2 = 0.0
        for sample in block:
            current = sample + coefficient * previous - previous2
            previous2, previous = previous, current
        strengths.append(math.sqrt(max(0, previous*previous + previous2*previous2 - coefficient*previous*previous2)) / len(block))
    strongest = max(range(len(frequencies)), key=strengths.__getitem__)
    if strengths[strongest] > 500: seen.setdefault(frequencies[strongest], start // 48000)
assert list(seen) == list(frequencies), f'missing or out-of-order tones: {seen}'
print(f'captured {len(raw)} bytes; tones in order at seconds {seen}')
recovered = pathlib.Path(sys.argv[1]).with_name('recovered.raw').read_bytes()
nonzero = sum(x != 0 for x in recovered)
assert nonzero > 50000, f'recovered capture lacks audio: {nonzero} nonzero bytes'
print(f'recovered capture {len(recovered)} bytes; nonzero bytes={nonzero}')
PY

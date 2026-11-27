# Sendspin source interoperability proof

This proof uses the actual `pp_cast::Sendspin` backend, the official
`aiosendspin` server implementation, and the official headless `sendspin`
player. The only audio sink is ALSA's `null` plugin. Podman runs all three in
one private `--internal` network and one network namespace; no host audio,
desktop, Sendspin server, or physical player is used.

The pinned reference versions are `aiosendspin 11.0.0` and `sendspin 9.1.0`.
The server is strict about spec compliance. The runner generates a private
fixture identity in its temporary `target/` directory, mounts it into the
server and client containers, derives the client ID with aiosendspin, and
leaves it connected for 180 seconds before approving it for unpaired `source@v1`.
The proof counts transport connections to confirm approval reuses the original
socket. The server requests the source stream, decodes the PCM, then forwards it through
the reference server to the official player. The fixture explicitly trusts the
player for `player@v1` and starts playback on `player.group`; it does not change
source group membership.
The Rust backend discovers the reference server over mDNS. The fixture server
connects to the reference player at its isolated pod IPv4 address on port 8928,
avoiding any player discovery dependency. The proof checks the official CLI's
`Stream STARTED` audio log because its metadata hook does not fire for this live
source.
The Rust example emits 100 ms, 48 kHz, stereo signed 16-bit PCM chunks and
changes queue metadata halfway through without restarting the source stream.
The server proof asserts increasing server-domain timestamps and logs the PCM
frame count. Its timestamp span should be close to the six-second stream
duration.

Run from the repository root:

```sh
bash proofs/sendspin/run.sh
```

The script builds the pinned Podman images, then creates per-run private
network, pod, and container names to avoid colliding with another proof run. It
runs `just cargo build -p pp-cast --example sendspin_proof` through the shared
Cargo lock. It stores sanitized client, reference-server, and reference-player
output under `proofs/sendspin/logs/`. Its temporary identity and pairing files
live in a task-created directory under this worktree's `target/` and are
removed on exit. The server and player containers, Podman pod, and private
network are stopped and removed by the exit trap.

When the shared Cargo lock is occupied and the same source revision already
has a built proof binary, set `PATINA_SENDSPIN_SKIP_BUILD=1` to reuse that
binary; the normal command above remains the reproducible build path.

## Music Assistant technical-preview setup

Open **Settings → Casting**, find Music Assistant, and choose **Pair**.
Use **Open Music Assistant** to go to Settings → Players on the discovered
server. Open Patina’s **Start setup → Pair device** action, paste the code from
Patina, then enable the **Sendspin Source** plugin and select Patina under
**Live Inputs** for a player or group. The status updates in Patina as Music
Assistant approves the input. Use **Forget pairing** to remove the stored
credential, then pair again from the same settings page.

The code is a private Sendspin pairing token. Advanced installations can
override the saved identity path with `PATINA_SENDSPIN_IDENTITY` and the web
address with `PATINA_MUSIC_ASSISTANT_URL`. See the official
[Sendspin spec](https://github.com/Sendspin/spec), [Music Assistant Sendspin
setup](https://www.music-assistant.io/player-support/sendspin/), and [Sendspin
Source plugin](https://www.music-assistant.io/plugins/sendspin-source/).

To exercise token pairing on a connection that has already been waiting, run
`PP_SENDSPIN_PAIRING=1 bash proofs/sendspin/run.sh`. The fixture enters the
token with the reference server's pairing API after 180 seconds, asserts one
transport connection, and verifies the reference player receives the audio.

Pause, seek, and stop flush the source stream and queued PCM. Natural queue
track changes retain the open stream and buffered audio. Patina remains the
queue owner; Music Assistant selects the downstream player/group.

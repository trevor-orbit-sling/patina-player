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

In Patina, select **Play on → Music Assistant**. Open **Settings → Casting** to
copy the pairing token and open Music Assistant on the discovered server.

1. In Music Assistant, open **Settings → Players → Patina Player → Start setup**.
   Choose **Pair device** and paste the token at **Enter the pairing token**.
2. Start a track in Patina. Its status changes to **Connected** as soon as
   Music Assistant approves the input.
3. In Music Assistant, choose the speaker or group that should play. Open
   **Browse** and press **Play** on **Sendspin Source (Patina Player)**. If
   several inputs are available, open the **Sendspin Source** folder first.
   Music Assistant 2.10.12 loads this plugin automatically.

Patina keeps a paired identity across reconnects. If an older Patina build already
paired successfully, reconnect to Music Assistant from the updated build first.
**Forget pairing** in Patina is available if you need to pair again.

The code is a private Sendspin pairing token. Advanced installations can
override the saved identity path with `PATINA_SENDSPIN_IDENTITY` and the web
address with `PATINA_MUSIC_ASSISTANT_URL`. See the official
[Sendspin spec](https://github.com/Sendspin/spec), [Music Assistant Sendspin
setup](https://www.music-assistant.io/player-support/sendspin/), and [Sendspin
Source plugin](https://www.music-assistant.io/plugins/sendspin-source/).

### Music Assistant 2.10.12 regression

Run `proofs/sendspin/ma-2.10.12.sh` from the repo root. The script starts the
official `ghcr.io/music-assistant/server:2.10.12` image on a private Podman
network with a reference speaker. It checks schema 65, replays the setup and
Browse API actions used by the Music Assistant UI, streams PCM, and verifies
playback and remembered pairing. It prints the location of raw logs under
`target/` and removes the proof's containers and network at exit.
[Captured proof](logs/ma-2.10.12.log)

The encrypted `client/hello` lists only `source@v1` in `supported_roles` and
includes `"source@v1_support": {"features": {"line_sense": true}}`. The
[aiosendspin 10.2.1 parser](https://github.com/Sendspin/aiosendspin/blob/10.2.1/aiosendspin/models/core.py#L492-L508)
drops `source@v1` when the support object is absent. Music Assistant then falls
back to its player type. Strict aiosendspin 11 closes the connection on this
older hello. If a server closes before its first activation, Patina retries
once without the support object and keeps that hello format for the session.
After approval, Patina sends `client/state` with
availability and signal state. It waits for `server/command` to start sharing
PCM. Music Assistant's pinned aiosendspin release sends that command to an
approved capture-only role even when the `playback` activity is absent.
[MA device classification](https://github.com/music-assistant/server/blob/2.10.12/music_assistant/providers/sendspin/provider.py#L1280-L1323)
· [Pinned source start handling](https://github.com/Sendspin/aiosendspin/blob/10.2.1/aiosendspin/server/roles/source/v1.py#L131-L151)

Patina writes connection, hello, pairing, approval, stream, and error events at
info level under `pp_cast::sendspin`.


To exercise token pairing on a connection that has already been waiting, run
`PP_SENDSPIN_PAIRING=1 bash proofs/sendspin/run.sh`. The fixture enters the
token with the reference server's pairing API after 180 seconds, asserts one
transport connection, and verifies the reference player receives the audio.

Pause, seek, and stop flush the source stream and queued PCM. Natural queue
track changes retain the open stream and buffered audio. Patina remains the
queue owner; Music Assistant selects the downstream player/group.

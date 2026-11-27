"""Isolated aiosendspin server that approves the proof source and player."""

import asyncio
import importlib.metadata
import logging
import os
import socket
from pathlib import Path

from aiosendspin.noise.keys import Identity
from aiosendspin.noise.pairing import PairingAttempt, PairMethod
from aiosendspin.noise.trust_store import InMemoryServerPairingStore
from aiosendspin.server.roles.source.events import SourceStreamStartedEvent
from aiosendspin.server.server import ClientAddedEvent, ClientConnectedEvent, SendspinServer


logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")


async def main() -> None:
    loop = asyncio.get_running_loop()
    private_key = Path("/proof/state/identity").read_bytes()
    if len(private_key) != 32:
        raise ValueError("proof identity must contain exactly 32 private-key bytes")
    identity = Identity.from_private_bytes(private_key)
    server = SendspinServer(
        loop,
        Identity.generate(),
        "Patina isolated Sendspin proof",
        pairing_store=InMemoryServerPairingStore(),
        allow_noncompliant_clients=False,
    )
    approval_delay = int(os.environ.get("PP_SENDSPIN_APPROVAL_DELAY", "180"))
    address = socket.gethostbyname(socket.gethostname())
    await server.start_server(
        port=8927,
        host="0.0.0.0",
        advertise_addresses=[address],
        discover_clients=False,
        zeroconf_interfaces=[address],
    )
    if os.environ.get("PP_SENDSPIN_NO_PLAYER") != "1":
        server.connect_to_client(
            f"ws://{address}:8928/sendspin",
            retry_initial_connection=True,
        )
    logging.info("REFERENCE aiosendspin=%s", importlib.metadata.version("aiosendspin"))
    logging.info("REFERENCE server started with strict compliance and delayed isolated approval")
    source_tasks: set[asyncio.Task[None]] = set()
    source_connections = 0

    async def relay(source_client, event: SourceStreamStartedEvent) -> None:
        player = next(
            (
                client
                for client in server.clients
                if client.name == "Patina Reference Player" and client.is_connected
            ),
            None,
        )
        if player is None:
            logging.error("reference player is not connected; cannot relay source PCM")
            return
        await server.trust_unpaired(player.client_id, approved_roles={"player"})
        for _ in range(20):
            if player.role("player@v1") is not None:
                break
            await asyncio.sleep(0.05)
        logging.info("REFERENCE player role is active: %s", player.role("player@v1") is not None)
        group = player.group
        playback = group.start_stream()
        playback.set_live_source(True)
        frames = 0
        chunks = 0
        first_timestamp = None
        previous_timestamp = None
        logging.info(
            "SOURCE activated: %s Hz %s-channel %s-bit PCM; relaying to reference player",
            event.audio_format.sample_rate,
            event.audio_format.channels,
            event.audio_format.bit_depth,
        )
        try:
            async for pcm, timestamp_us in event.handle:
                if first_timestamp is None:
                    first_timestamp = timestamp_us
                if previous_timestamp is not None and timestamp_us <= previous_timestamp:
                    raise RuntimeError("source timestamps are not increasing")
                previous_timestamp = timestamp_us
                chunks += 1
                frames += len(pcm) // (event.audio_format.channels * (event.audio_format.bit_depth // 8))
                playback.prepare_audio(pcm, event.audio_format)
                await playback.commit_audio()
                if chunks in (1, 30, 60):
                    logging.info(
                        "PCM delivered to aiosendspin: chunks=%d frames=%d server_timestamp_us=%d",
                        chunks,
                        frames,
                        timestamp_us,
                    )
        finally:
            logging.info(
                "SOURCE stream ended: chunks=%d frames=%d timestamp_span_us=%d",
                chunks,
                frames,
                0 if first_timestamp is None or previous_timestamp is None else previous_timestamp - first_timestamp,
            )

    async def watch_source(client) -> None:
        if client.client_id != identity.peer_id:
            raise RuntimeError("unexpected Sendspin source identity")
        logging.info("waiting %s seconds before enabling source", approval_delay)
        await asyncio.sleep(approval_delay)
        if os.environ.get("PP_SENDSPIN_PAIRING") == "1":
            psk = Path("/proof/state/identity.pairing-psk").read_bytes()
            await server.initiate_pairing(
                client.client_id,
                PairingAttempt(method=PairMethod.PAIRING_PSK, pairing_psk=psk, client_id=client.client_id),
            )
            logging.info("paired Patina on its open socket")
        else:
            await server.trust_unpaired(client.client_id, approved_roles={"source"})
        logging.info("approved source after %s seconds on its original connection", approval_delay)
        client.add_event_listener(
            lambda _client, event: source_tasks.add(
                asyncio.create_task(relay(client, event))
            )
            if isinstance(event, SourceStreamStartedEvent)
            else None
        )
        for _ in range(100):
            if (role := client.role("source@v1")) is not None:
                role.request_start()
                logging.info("requested source stream from aiosendspin source role")
                return
            await asyncio.sleep(0.1)
        raise TimeoutError("reference server never activated source@v1")

    def on_client(_server, event) -> None:
        nonlocal source_connections
        if not isinstance(event, (ClientConnectedEvent, ClientAddedEvent)):
            return
        if event.client_id != identity.peer_id:
            return
        if isinstance(event, ClientConnectedEvent):
            source_connections += 1
            logging.info("Patina connection #%s", source_connections)
        elif (client := server.get_client(event.client_id)) is not None:
            source_tasks.add(asyncio.create_task(watch_source(client)))

    server.add_event_listener(on_client)
    try:
        await asyncio.Event().wait()
    finally:
        for task in source_tasks:
            task.cancel()
        await server.close()


asyncio.run(main())

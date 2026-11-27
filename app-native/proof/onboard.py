#!/usr/bin/python3
import os
import time
from certificate import endpoint
from session import Session, ROOT

s = Session(os.environ.get("PP_PROOF_PROFILE", "first-run"))
try:
    s.prepare()
    s.start([ROOT / "target/debug/patina-player-native"], "app")
    s.press("Connect a server")
    s.fill("Server address", "http://127.0.0.1:4533")
    s.fill("Username", "admin")
    s.fill("Password or API key", "patina-dev-only")
    s.press("Test connection")
    print(
        "HTTP response:",
        [(k, n) for n, k, _ in s.nodes() if "http" in n.lower()],
        flush=True,
    )
    s.press("Allow plain HTTP")
    s.fill("Server address", "http://127.0.0.1:9")
    s.press("Test connection")
    s.find("Cannot reach the music server. Check the address and connection.")
    print("Unreachable host classified", flush=True)
    s.fill("Server address", "http://127.0.0.1:4533")
    s.fill("Password or API key", "invalid-dev-password")
    s.press("Test connection")
    assert any("Sign-in failed" in name for name, _, _ in s.nodes())
    print("Wrong password classified", flush=True)
    s.fill("Password or API key", "patina-dev-only")
    with endpoint(s.profile) as (address, fingerprint):
        s.fill("Server address", address)
        s.press("Test connection")
        s.find("Trust this fingerprint")
        assert any(
            fingerprint in name.replace(":", "").lower() for name, _, _ in s.nodes()
        )
        s.press("Trust this fingerprint")
        s.press("Test connection")
        time.sleep(0.5)
        success = False
        for _ in range(20):
            labels = [n for n, k, _ in s.nodes() if k == "label"]
            if any("extensions" in n for n in labels):
                success = True
                break
            time.sleep(0.1)
        assert success, [
            n
            for n in labels
            if any(
                t in n
                for t in [
                    "server",
                    "TLS",
                    "failed",
                    "HTTP",
                    "connection",
                    "Subsonic",
                    "certificate",
                ]
            )
        ]
        print(
            "Verified the displayed SHA-256 fingerprint and tested the pinned TLS connection",
            flush=True,
        )
    s.fill("Server address", "http://127.0.0.1:4533")
    s.press("Test connection")
    time.sleep(0.5)
    print("Probe:", [n for n, _, _ in s.nodes() if "extensions" in n], flush=True)
    s.press("Connect")
    s.find("Sync your library", timeout=30)
    s.find("Continue while syncing", timeout=12)
    time.sleep(0.3)
    s.press("Continue while syncing")
    s.find("Make Patina yours")
    s.press("Open Home")
    s.find("Jump")
    print("Onboarding reached Home", flush=True)
    deadline = time.monotonic() + 1200
    while "Synced ·" not in (s.profile / "app.log").read_text():
        if time.monotonic() > deadline:
            raise RuntimeError("Full sync timed out")
        time.sleep(2)
    print(
        [
            line
            for line in (s.profile / "app.log").read_text().splitlines()
            if "Synced ·" in line
        ][-1],
        flush=True,
    )
    s.find("Tracks · 100,006", timeout=20)
    print(
        "Home navigation",
        [
            (n, k)
            for n, k, _ in s.nodes()
            if n.startswith(("Albums", "Tracks", "Playlists"))
        ],
        flush=True,
    )
    s.ctrl_k()
    s.find("Jump search")
    print("Ctrl+K opened Jump", flush=True)
    s.key(0xFF1B, True)
    s.key(0xFF1B, False)
finally:
    s.close()

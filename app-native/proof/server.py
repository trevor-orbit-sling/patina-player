#!/usr/bin/python3
"""Exercise saved credentials and local account edits in the private synced profile."""

import os
from session import ROOT, Session

s = Session(os.environ.get("PP_PROOF_PROFILE", "full-library"))
try:
    s.prepare()
    s.start([ROOT / "target/debug/patina-player-native"], "server-settings")
    s.find("Jump")
    s.press("Settings")
    s.press("Server")
    s.find("Server write permissions")
    s.fill("Server name", "Patina proof library")
    s.press("Rename")
    s.find("Patina proof library", "label")
    s.press("Edit connection")
    s.find("Password or API key")
    s.press("Test connection")
    s.find("navidrome 0.64.2 (10114574) · 7 extensions")
    s.press("Connect")
    s.find("Edit connection")
    s.press("Remove server…")
    s.find("Remove Patina proof library?")
    s.press("Cancel")
    s.find("Edit connection")
    print(
        "Renamed the local alias, tested the saved credential, saved the edit and cancelled removal."
    )
finally:
    s.close()

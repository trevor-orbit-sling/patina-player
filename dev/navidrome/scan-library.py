#!/usr/bin/env python3
import subprocess

subprocess.run(["podman", "exec", "patina-player-navidrome", "navidrome", "scan", "--full"], check=True)

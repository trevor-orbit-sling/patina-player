#!/usr/bin/env bash
set -euo pipefail

ROOT="${XDG_DATA_HOME:-$HOME/.local/share}/patina-player-dev"
MUSIC="$ROOT/music"
DATA="$ROOT/navidrome"
CONTAINER=patina-player-navidrome

mkdir -p "$MUSIC" "$DATA" "$ROOT/proof"

case "${1:-}" in
  up)
    if podman container exists "$CONTAINER"; then
      podman start "$CONTAINER" >/dev/null
    else
      podman run -d --name "$CONTAINER" --restart=unless-stopped \
        -p 127.0.0.1:4533:4533 \
        -e ND_LOGLEVEL=info \
        -e ND_SCANSCHEDULE= \
        -e ND_DEFAULTSHARENAME="Patina Player local test library" \
        -e ND_DEFAULTSHAREURL="http://localhost:4533" \
        -e ND_BASEURL= \
        -v "$DATA:/data:Z" -v "$MUSIC:/music:ro,Z" \
        docker.io/deluan/navidrome:0.64.2 >/dev/null
    fi
    echo "Navidrome starting at http://127.0.0.1:4533; local-only development credentials: admin / patina-dev-only"
    for attempt in $(seq 1 60); do
      if curl --fail --silent http://127.0.0.1:4533/app/ >/dev/null; then
        echo "Navidrome is ready"
        ./dev/navidrome/bootstrap-admin.py
        exit 0
      fi
      sleep 2
    done
    podman logs "$CONTAINER"
    exit 1
    ;;
  scan)
    ./dev/navidrome/scan-library.py
    ;;
  down)
    podman stop "$CONTAINER" >/dev/null 2>&1 || true
    echo "Stopped $CONTAINER (library and credentials remain under $ROOT)."
    ;;
  *)
    echo "Usage: $0 {up|scan|down}" >&2
    exit 2
    ;;
esac

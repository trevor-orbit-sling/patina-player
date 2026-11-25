#!/usr/bin/env bash
# Open one of the native UI bake-off prototypes on the live desktop.
# Usage: tools/spikes/open.sh slint|iced|blitz
# Uses a copy of the dev test library (8,003 albums) and a sample of covers from your own
# Patina Player cover cache. Nothing is written to your real profile or server.
set -euo pipefail
which="${1:-}"
W=/home/trevor/Development/worktrees
case "$which" in
  slint) bin="$W/patina-player-slint/target/slint-clean-measured/release/patina-slint-spike" ;;
  iced)  bin="$W/patina-player-iced/target/neutral-release/release/patina-iced-spike" ;;
  blitz) bin="$W/patina-player-blitz/target/blitz-neutral-release/release/pp-spike-blitz" ;;
  *) echo "usage: $0 slint|iced|blitz" >&2; exit 2 ;;
esac
[ -x "$bin" ] || { echo "missing build: $bin" >&2; exit 1; }
scratch="${XDG_CACHE_HOME:-$HOME/.cache}/patina-spike/open-$which"
mkdir -p "$scratch/covers"
sqlite3 "${XDG_CACHE_HOME:-$HOME/.cache}/patina-spike/library.sqlite" ".backup '$scratch/library.sqlite'"
if [ -z "$(ls -A "$scratch/covers")" ]; then
  n=0
  for f in "${XDG_CACHE_HOME:-$HOME/.cache}"/io.github.trevororbitsling.PatinaPlayer/covers/*; do
    file -b "$f" | grep -q '^JPEG' || continue
    cp -n "$f" "$scratch/covers/cover-$n.jpg"; n=$((n+1)); [ "$n" -ge 40 ] && break
  done
fi
export PP_SPIKE_DB="$scratch/library.sqlite" PP_SPIKE_COVER_DIR="$scratch/covers" PP_SPIKE_COVERS="$scratch/covers"
exec "$bin"

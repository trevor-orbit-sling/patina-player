#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${1:-}"
if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
  echo "Usage: just release VERSION" >&2
  exit 2
fi

cd "$ROOT"
python3 scripts/release.py "$VERSION" --prepare-only
cd app
pnpm tauri build --bundles appimage,deb,rpm
cd "$ROOT"
python3 scripts/release.py "$VERSION"

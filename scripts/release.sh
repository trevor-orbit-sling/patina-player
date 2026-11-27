#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
version=${1:?usage: release.sh VERSION [ARCH [--stage-only]]}
arch=${2:-$(uname -m)}
python3 scripts/release.py "$version" --arch "$arch" --prepare-only
appstreamcli validate --pedantic --no-net --override=cid-contains-uppercase-letter=info packaging/*.metainfo.xml
./scripts/package-native.sh "$version" "$arch"
python3 scripts/release.py "$version" --arch "$arch" "${@:3}"

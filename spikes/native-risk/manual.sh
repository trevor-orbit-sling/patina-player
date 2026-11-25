#!/usr/bin/env bash
# Trevor runs this deliberately on his own GNOME Wayland desktop, after building.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
profile="$(mktemp -d /tmp/patina-native-risk-manual-XXXXXX)"
mkdir -p "$profile"/{config,data,cache,state}
export XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data"
export XDG_CACHE_HOME="$profile/cache" XDG_STATE_HOME="$profile/state"
bin="$root/target/native-risk/release/patina-native-risk"; [ -x "$bin" ] || bin="$root/target/native-risk/debug/patina-native-risk"
exec "$bin"

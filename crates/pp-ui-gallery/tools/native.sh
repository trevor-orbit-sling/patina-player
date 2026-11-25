#!/usr/bin/env bash
# Run from the repository root with the debug build available.
set -euo pipefail
if [[ ${PP_HEADLESS:-} != 1 ]]; then exec app/proof/tools/headless.sh bash "$0" "$@"; fi
uptime
target/debug/pp-ui-gallery --capture crates/pp-ui-gallery/proof
uptime

#!/usr/bin/env bash
# Run from the repository root. Only launch browsers under the private compositor.
set -euo pipefail
if [[ ${PP_HEADLESS:-} != 1 ]]; then exec app/proof/tools/headless.sh bash "$0" "$@"; fi
profile="$XDG_CONFIG_HOME/chromium-proof"
export BH_RUNTIME_DIR="$XDG_RUNTIME_DIR/harness" BH_CONFIG_DIR="$XDG_CONFIG_HOME/harness"
export BH_RECORD=0 BH_TELEMETRY=0
/opt/google/chrome/chrome --headless --no-first-run --disable-background-networking \
    --disable-component-update --disable-extensions --disable-sync --hide-scrollbars \
    --user-data-dir="$profile" --remote-debugging-port=0 about:blank >"$XDG_RUNTIME_DIR/chrome.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
for ((i=0; i<100; i++)); do [[ -s "$profile/DevToolsActivePort" ]] && break; sleep 0.1; done
port=$(head -1 "$profile/DevToolsActivePort")
export BU_CDP_URL="http://127.0.0.1:$port"
case "${1:-}" in
    "") script=master ;;
    --compare) script=compare ;;
    *) echo "Usage: $0 [--compare]" >&2; exit 2 ;;
esac
browser-harness < "crates/pp-ui-gallery/tools/$script.py"

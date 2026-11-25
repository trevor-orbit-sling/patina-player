#!/usr/bin/env bash
# Run inside app/proof/tools/headless.sh. A new browser profile is private to this invocation.
set -euo pipefail
test "${PP_HEADLESS:-0}" = 1
test "$WAYLAND_DISPLAY" = pp-proof
test -z "${DISPLAY:-}"
script=${1:?supply the browser-harness Python script}
if [[ -n ${CHROMIUM_BINARY:-} ]]; then
    chrome=$CHROMIUM_BINARY
elif command -v chromium >/dev/null; then
    chrome=$(command -v chromium)
else
    chrome=$(find "$HOME/.cache/ms-playwright" -type f -name chrome | sort -V | tail -1)
fi
profile=$(mktemp -d "$XDG_CACHE_HOME/polish-chromium-XXXXXX")
"$chrome" --headless --disable-gpu --no-first-run --disable-background-networking --disable-sync \
    --remote-debugging-port=0 --user-data-dir="$profile" about:blank >"$XDG_RUNTIME_DIR/chromium.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
for i in {1..80}; do
    [[ -s $profile/DevToolsActivePort ]] && break
    sleep .15
done
export BU_CDP_URL="http://127.0.0.1:$(head -1 "$profile/DevToolsActivePort")"
export BU_NAME="patina-polish-$$" BH_OPEN_LIVE_URL=0
browser-harness <"$script"

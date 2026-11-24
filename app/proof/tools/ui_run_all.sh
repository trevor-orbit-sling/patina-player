#!/usr/bin/env bash
# Run every roadmap 1.1/1.3/1.4/1.6 proof against the release binary, each section in its own private
# headless session (headless.sh prints the FUSE mounts before and after each one). Text logs land in
# app/proof/ (tracked), screenshots in app/proof/ui/ (git-ignored). Nothing is deleted.
#
# Usage: app/proof/tools/ui_run_all.sh [flows|states|fling|onboarding|settings|playback|omarchy]...
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
export PP_BINARY="${PP_BINARY:-$root/target/release/patina-player}"
want="${*:-flows states fling}"
status=0
run() { echo "== $*"; "$here/headless.sh" uv run --with selenium --with pillow python "$here/$1" "${@:2}" || status=1; }
for group in $want; do
  case "$group" in
    flows)  for s in signin browse jump np; do run ui_flows.py "$s"; done ;;
    states) for s in keyboard states worst modes; do run ui_states.py "$s"; done ;;
    fling)  run ui_fling.py ;;
    onboarding) run ui_onboarding.py ;;
    settings) run ui_settings.py ;;
    playback) PP_HEADLESS_AUDIO=1 run ui_playback.py ;;
    omarchy) run ui_omarchy.py ;;
  esac
done
exit $status

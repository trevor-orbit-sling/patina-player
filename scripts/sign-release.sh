#!/usr/bin/env bash
# Sign exactly the files listed by release.py. Fail if the key does not match the shipped public key.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
stage=${1:?release directory required}
shift
key="${XDG_CONFIG_HOME:-$HOME/.config}/patina-player-release/minisign.key"
pub="$root/packaging/minisign.pub"
cd "$stage"
if [[ -v MINISIGN_SECRET_KEY ]]; then
  : "${MINISIGN_SECRET_KEY:?The release signing secret is empty}"
  key=$(mktemp "${RUNNER_TEMP:-/tmp}/patina-minisign.XXXXXXXX")
  trap 'rm -f -- "$key"' EXIT
  printf '%s\n' "$MINISIGN_SECRET_KEY" >"$key"
  unset MINISIGN_SECRET_KEY
fi
if command -v minisign >/dev/null; then
  signer=(minisign -S -s "$key" -p "$pub" -m "$@")
else
  # Keep the local Podman fallback for Fedora hosts without minisign installed.
  # shellcheck disable=SC2016 # The container shell expands its own positional parameters.
  signer=(podman run --rm -i -v "$key:/k/key:ro,Z" -v "$pub:/k/pub:ro,Z" -v "$stage:/d:Z" \
    -w /d registry.fedoraproject.org/fedora:latest bash -ec '
      dnf -qy install minisign >/dev/null
      minisign -S -s /k/key -p /k/pub -m "$@"
      for file do minisign -V -p /k/pub -m "$file"; done
    ' bash "$@")
fi
if [[ -v MINISIGN_PASSWORD ]]; then
  printf '%s\n' "$MINISIGN_PASSWORD" | "${signer[@]}"
else
  "${signer[@]}"
fi
if command -v minisign >/dev/null; then
  for file do minisign -V -p "$pub" -m "$file"; done
fi

#!/usr/bin/env bash
# Type-check crates for Windows inside a container. Nothing is installed on the host.
#
#   scripts/check-windows.sh pp-library pp-audio     cargo check
#   scripts/check-windows.sh --clippy pp-desktop     Clippy with -D warnings
#   scripts/check-windows.sh --tests pp-app          include tests, examples and benches
#
# It uses the GNU (mingw) Windows target and never links or runs anything, so CI's MSVC job is still the
# real proof. Cargo.lock must be up to date: the checkout is mounted read-only.
#
# Everything it keeps is in Podman. To remove all of it:
#   podman volume rm patina-player-check-windows
#   podman rmi localhost/patina-player-check-windows docker.io/library/debian:trixie-slim
set -euo pipefail

usage() { sed -n '2,14s/^# \{0,1\}//p' "$0"; }

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target=x86_64-pc-windows-gnu
command=check
extra=()
crates=()
for arg in "$@"; do
  case "$arg" in
    --clippy) command=clippy ;;
    --tests) extra+=(--all-targets) ;;
    -h | --help) usage; exit 0 ;;
    -*) echo "unknown option: $arg" >&2; usage >&2; exit 2 ;;
    *) crates+=(-p "$arg") ;;
  esac
done
((${#crates[@]})) || { usage >&2; exit 2; }

# Share the justfile's machine-wide build lock. --close keeps it out of Podman's helper processes.
if [[ "${PATINA_CHECK_WINDOWS_LOCKED:-}" != 1 ]]; then
  PATINA_CHECK_WINDOWS_LOCKED=1 exec flock --close \
    "${XDG_RUNTIME_DIR:-/tmp}/patina-player-heavy.lock" "$0" "$@"
fi

toolchain="$(sed -n 's/^channel = "\([^"]*\)"$/\1/p' "$root/rust-toolchain.toml")"
image="localhost/patina-player-check-windows:$toolchain"
if ! podman image exists "$image"; then
  podman build --build-arg "RUST_TOOLCHAIN=$toolchain" \
    -f "$root/packaging/Containerfile.check-windows" -t "$image" "$root/packaging"
fi

cargo_args=("$command" --locked --target "$target" "${crates[@]}" "${extra[@]}")
[[ "$command" == clippy ]] && cargo_args+=(-- -D warnings)

# The cache is shared between worktrees that all appear as /work. Cargo compares file times, so it could
# take another worktree's result for this one's. Forget our own crates whenever the worktree changes.
# shellcheck disable=SC2016 # Expanded by the shell in the container.
exec podman run --rm --init --security-opt label=disable \
  -v "$root:/work:ro" -v patina-player-check-windows:/cache \
  -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target \
  -e CARGO_BUILD_JOBS=4 -e CARGO_INCREMENTAL=0 -e CARGO_PROFILE_DEV_DEBUG=0 \
  -e "WORKTREE=$root" -e "TARGET=$target" \
  "$image" bash -euo pipefail -c '
    if [[ "$(cat /cache/worktree 2>/dev/null)" != "$WORKTREE" ]]; then
      members=()
      for manifest in app-native/Cargo.toml crates/*/Cargo.toml; do
        members+=(-p "$(sed -n "s/^name = \"\([^\"]*\)\"\$/\1/p" "$manifest" | head -n1)")
      done
      cargo clean --quiet --locked "${members[@]}"
      cargo clean --quiet --locked --target "$TARGET" "${members[@]}"
      echo "$WORKTREE" >/cache/worktree
    fi
    exec cargo "$@"
  ' bash "${cargo_args[@]}"

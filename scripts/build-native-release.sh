#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IMAGE="patina-player-build:ubuntu-22.04"

if ! command -v podman >/dev/null 2>&1; then
  echo "podman is required to build the glibc 2.35 release binary" >&2
  exit 1
fi

cd "$ROOT"
toolchain="$(sed -n 's/^channel = "\([^"]*\)"$/\1/p' rust-toolchain.toml)"
podman build --pull=missing --build-arg "RUST_TOOLCHAIN=$toolchain" \
  -f Containerfile.release -t "$IMAGE" packaging
mkdir -p target/container-cargo
podman run --rm --userns=keep-id --user "$(id -u):$(id -g)" \
  --security-opt label=disable \
  -e CARGO_HOME=/work/target/container-cargo \
  -e RUSTUP_HOME=/opt/rustup \
  -e PATH=/opt/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
  -v "$ROOT:/work:rw" -w /work "$IMAGE" \
  cargo build --release --locked -p patina-player-native

max_glibc="$(readelf --version-info target/release/patina-player-native \
  | sed -n 's/.*Name: GLIBC_\([0-9.]*\).*/\1/p' | sort -Vu | tail -n1)"
if [[ "$max_glibc" != 2.35 ]]; then
  echo "expected maximum GLIBC_2.35, found GLIBC_${max_glibc:-unknown}" >&2
  readelf --version-info target/release/patina-player-native | grep 'Name: GLIBC_' >&2 || true
  exit 1
fi

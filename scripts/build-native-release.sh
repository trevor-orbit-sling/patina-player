#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IMAGE="patina-player-build:ubuntu-24.04"

engine="${CONTAINER_ENGINE:-podman}"
if ! command -v "$engine" >/dev/null 2>&1; then
  echo "$engine is required to build the glibc 2.39 release binary" >&2
  exit 1
fi

cd "$ROOT"
toolchain="$(sed -n 's/^channel = "\([^"]*\)"$/\1/p' rust-toolchain.toml)"
"$engine" build --build-arg "RUST_TOOLCHAIN=$toolchain" \
  -f packaging/Containerfile.release -t "$IMAGE" packaging
mkdir -p target/container-cargo
userns=()
if [[ "$engine" == podman ]]; then userns=(--userns=keep-id); fi
"$engine" run --rm "${userns[@]}" --user "$(id -u):$(id -g)" \
  --security-opt label=disable \
  -e CARGO_BUILD_JOBS=4 -e LASTFM_API_KEY -e LASTFM_SHARED_SECRET \
  -e CARGO_PROFILE_RELEASE_LTO -e CARGO_PROFILE_RELEASE_CODEGEN_UNITS \
  -e CARGO_HOME=/work/target/container-cargo \
  -e RUSTUP_HOME=/opt/rustup \
  -e PATH=/opt/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
  -v "$ROOT:/work:rw" -w /work "$IMAGE" \
  cargo build --release --locked -p patina-player-native

max_glibc="$(readelf --version-info target/release/patina-player-native \
  | sed -n 's/.*Name: GLIBC_\([0-9.]*\).*/\1/p' | sort -Vu | tail -n1)"
if [[ -z "$max_glibc" || "$(printf '%s\n' 2.39 "$max_glibc" | sort -V | tail -n1)" != 2.39 ]]; then
  echo "expected GLIBC_2.39 or earlier, found GLIBC_${max_glibc:-unknown}" >&2
  readelf --version-info target/release/patina-player-native | grep 'Name: GLIBC_' >&2 || true
  exit 1
fi

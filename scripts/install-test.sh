#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROOF="$ROOT/dev/proof"
mkdir -p "$PROOF"
shopt -s nullglob
packages=("$ROOT"/target/release/bundle/rpm/*.rpm)
apps=("$ROOT"/target/release/bundle/appimage/*.AppImage)
debs=("$ROOT"/target/release/bundle/deb/*.deb)
((${#packages[@]} == 1 && ${#apps[@]} == 1 && ${#debs[@]} == 1)) || { echo "Expected one RPM, AppImage, and DEB. Run just bundle first." >&2; exit 1; }

rpm_dir="$PROOF/rpm-extract"
rm -rf "$rpm_dir" && mkdir -p "$rpm_dir"
rpm2cpio "${packages[0]}" > "$PROOF/rpm-payload.cpio"
(cd "$rpm_dir" && cpio -idm --quiet < "$PROOF/rpm-payload.cpio")
rpm_bin=$(find "$rpm_dir" -type f -name patina-player -print -quit)
test -n "$rpm_bin"
file "$rpm_bin" | tee "$PROOF/rpm-binary.log"
ldd "$rpm_bin" | tee "$PROOF/rpm-ldd.log"
if grep -q 'not found' "$PROOF/rpm-ldd.log"; then echo "RPM binary has unresolved shared libraries" >&2; exit 1; fi
if command -v xvfb-run >/dev/null; then
  if timeout 20s xvfb-run -a "$rpm_bin" >"$PROOF/rpm-launch.log" 2>&1; then code=0; else code=$?; fi
  [[ ${code:-0} == 124 || ${code:-0} == 0 ]] || { cat "$PROOF/rpm-launch.log"; exit "$code"; }
  echo "RPM extracted binary remained alive until timeout or clean exit" | tee -a "$PROOF/rpm-launch.log"
else
  if timeout 20s "$rpm_bin" >"$PROOF/rpm-launch.log" 2>&1; then code=0; else code=$?; fi
  [[ ${code:-0} == 124 || ${code:-0} == 0 ]] || { cat "$PROOF/rpm-launch.log"; exit "$code"; }
  echo "RPM extracted binary ran until timeout or clean exit without xvfb-run" | tee -a "$PROOF/rpm-launch.log"
fi

chmod +x "${apps[0]}"
if command -v xvfb-run >/dev/null; then
  if APPIMAGE_EXTRACT_AND_RUN=1 timeout 20s xvfb-run -a "${apps[0]}" >"$PROOF/appimage-launch.log" 2>&1; then code=0; else code=$?; fi
  [[ ${code:-0} == 124 || ${code:-0} == 0 ]] || { cat "$PROOF/appimage-launch.log"; exit "$code"; }
else
  if APPIMAGE_EXTRACT_AND_RUN=1 timeout 20s "${apps[0]}" >"$PROOF/appimage-launch.log" 2>&1; then code=0; else code=$?; fi
  [[ ${code:-0} == 124 || ${code:-0} == 0 ]] || { cat "$PROOF/appimage-launch.log"; exit "$code"; }
fi
echo "AppImage launch completed (exit ${code:-0})" | tee -a "$PROOF/appimage-launch.log"

podman run --rm -v "${debs[0]}:/tmp/patina-player.deb:ro,Z" ubuntu:24.04 bash -lc \
  'apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq xvfb libwebkit2gtk-4.1-0 libgtk-3-0 libayatana-appindicator3-1 > /tmp/install.log 2>&1 && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq /tmp/patina-player.deb >> /tmp/install.log 2>&1 && command -v patina-player && echo "DEB installed successfully in Ubuntu 24.04" && ldd /usr/bin/patina-player > /tmp/ldd.log && ! grep -q "not found" /tmp/ldd.log && cat /tmp/ldd.log && (timeout 20s xvfb-run -a patina-player || test "$?" = 124)' \
  >"$PROOF/deb-ubuntu-install.log" 2>&1
cat "$PROOF/deb-ubuntu-install.log"
echo "Install tests passed. Logs: $PROOF" 

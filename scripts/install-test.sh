#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
if [[ -n "${1:-}" ]]; then
  STAGE="$(realpath "$1")"
else
  STAGE="$ROOT/target/release/bundle"
fi
PROOF="$ROOT/dev/proof"
mkdir -p "$PROOF"
TMP="$(mktemp -d "$PROOF/install-test.XXXXXX")"
# This private directory is created by this invocation and removed by its EXIT trap.
trap 'rm -rf -- "$TMP"' EXIT
mkdir -p "$TMP/rpm-root"
shopt -s nullglob

if [[ "$STAGE" == */bundle ]]; then
  rpms=("$STAGE"/rpm/*.rpm)
  apps=("$STAGE"/appimage/*.AppImage)
  debs=("$STAGE"/deb/*.deb)
else
  rpms=("$STAGE"/*.rpm)
  apps=("$STAGE"/*.AppImage)
  debs=("$STAGE"/*.deb)
fi
archives=("$STAGE"/patina-player-bin-*-x86_64.tar.gz)
((${#rpms[@]} == 1 && ${#apps[@]} == 1 && ${#debs[@]} == 1)) || {
  echo "Expected exactly one RPM, AppImage, and DEB in $STAGE" >&2; exit 1;
}
{
  printf 'Native package sizes (bytes):\n'
  stat -c '%n %s' "${rpms[0]}" "${apps[0]}" "${debs[0]}"
  printf 'Tauri AppImage baseline from roadmap Phase 0: 116391936 bytes (111 MiB)\n'
  printf 'Historical Tauri DEB/RPM byte sizes were not recorded in tracked release notes.\n'
} | tee "$PROOF/package-sizes.txt"

# Fedora proof: extract the RPM payload without installing into the host, then
# launch both the extracted binary and AppImage in the private Mutter session.
rpm2cpio "${rpms[0]}" > "$TMP/rpm-payload.cpio"
(cd "$TMP/rpm-root" && cpio -idm --quiet < "$TMP/rpm-payload.cpio")
rpm_bin="$(find "$TMP/rpm-root" -type f -name patina-player-native -print -quit)"
test -n "$rpm_bin"
ldd "$rpm_bin" > "$PROOF/fedora-rpm-ldd.log"
if grep -q 'not found' "$PROOF/fedora-rpm-ldd.log"; then echo "RPM binary has unresolved libraries" >&2; exit 1; fi
run_gui() {
  local name="$1"; shift
  local status
  if [[ -x "$ROOT/app/proof/tools/headless.sh" ]]; then
  if WAYLAND_DEBUG=1 timeout 20s "$ROOT/app/proof/tools/headless.sh" "$@" > "$PROOF/$name.log" 2>&1; then status=0; else status=$?; fi
  else
    echo "app/proof/tools/headless.sh is required to avoid opening a live window" >&2
    return 1
  fi
  [[ "$status" == 0 || "$status" == 124 ]] || { cat "$PROOF/$name.log"; return "$status"; }
  grep -Eq 'wl_surface.*attach\(wl_buffer' "$PROOF/$name.log" || { echo "$name did not attach a rendered Wayland buffer" >&2; return 1; }
  grep -Eq 'wl_surface.*commit\(' "$PROOF/$name.log" || { echo "$name did not commit a Wayland frame" >&2; return 1; }
  echo "launch remained healthy through first-frame startup window (status $status)" >> "$PROOF/$name.log"
}
run_gui fedora-rpm-launch "$rpm_bin"
chmod +x "${apps[0]}"
APPIMAGE_EXTRACT_AND_RUN=1 run_gui fedora-appimage-launch "${apps[0]}"
echo "Fedora 45 RPM extraction/run and AppImage launch passed" | tee "$PROOF/fedora.log"

matrix_status=0
for distro in ubuntu:22.04 ubuntu:24.04 debian:13; do
  name="${distro//:/-}"
  log="$PROOF/$name-install.log"
  if ! podman run --rm -v "${debs[0]}:/tmp/patina-player.deb:ro,Z" -v "$PROOF:/proof:Z" -v "$ROOT/scripts/xvfb-launch-check.sh:/tmp/xvfb-launch-check.sh:ro,Z" "$distro" bash -lc \
    "apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq xvfb x11-utils x11-apps libgtk-3-0 libwayland-client0 libxkbcommon0 libegl1 libfontconfig1 libfreetype6 libx11-6 libxkbcommon-x11-0 > /tmp/deps.log 2>&1 && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq /tmp/patina-player.deb >> /tmp/install.log 2>&1 && command -v patina-player-native && ldd /usr/bin/patina-player-native > /proof/$name-ldd.log && ! grep -q 'not found' /proof/$name-ldd.log && timeout 30s xvfb-run -a bash /tmp/xvfb-launch-check.sh $name || { cat /tmp/patina-player-$name.log 2>/dev/null || true; cat /proof/$name-ldd.log 2>/dev/null || true; exit 1; } && DEBIAN_FRONTEND=noninteractive apt-get purge -y -qq patina-player-native >> /tmp/install.log 2>&1 && ! command -v patina-player-native && echo 'install, first frame, purge passed'" \
    > "$log" 2>&1; then
    matrix_status=1
  fi
  cat "$log"
done

# Arch proof consumes the Debian bundle held inside the staged binary tarball.
# The container is disposable and makepkg runs as an unprivileged builder.
if ((${#archives[@]} == 1)); then
  python3 - "${archives[0]}" "$TMP" <<'PY'
import sys, tarfile
with tarfile.open(sys.argv[1], "r:gz") as tar:
    tar.extractall(sys.argv[2], filter="data")
PY
  staged_deb="$(find "$TMP" -maxdepth 1 -name '*.deb' -print -quit)"
else
  staged_deb="${debs[0]}"
fi
test -n "$staged_deb"
makepkg_dir="$TMP/aur"
mkdir -p "$makepkg_dir"
cp "$ROOT/packaging/aur/patina-player-bin/PKGBUILD" "$makepkg_dir/PKGBUILD"
pkgver="$(sed -n 's/^pkgver=//p' "$makepkg_dir/PKGBUILD")"
deb_name="patina-player-$pkgver.deb"
deb_sha="$(sha256sum "$staged_deb" | cut -d' ' -f1)"
license_sha="$(sha256sum "$ROOT/LICENSE" | cut -d' ' -f1)"
python3 - "$makepkg_dir/PKGBUILD" "$deb_name" "$deb_sha" "$license_sha" <<'PY'
import pathlib, re, sys
path = pathlib.Path(sys.argv[1])
text = path.read_text()
text = re.sub(r'^source=\(.*?^\s*"LICENSE::[^\n]+\)$',
              f'source=("{sys.argv[2]}::file:///tmp/{sys.argv[2]}" "LICENSE::file:///tmp/patina-LICENSE")',
              text, flags=re.M | re.S)
text = re.sub(r'^sha256sums=.*$', f"sha256sums=('{sys.argv[3]}' '{sys.argv[4]}')", text, count=1, flags=re.M)
path.write_text(text)
PY
chmod -R a+rwx "$makepkg_dir"
arch_status=0
podman run --rm -v "$makepkg_dir:/build:Z" -v "$staged_deb:/tmp/$deb_name:ro,Z" -v "$ROOT/LICENSE:/tmp/patina-LICENSE:ro,Z" -v "$PROOF:/proof:Z" -v "$ROOT/scripts/xvfb-launch-check.sh:/tmp/xvfb-launch-check.sh:ro,Z" archlinux:latest bash -lc \
  'pacman -Syu --noconfirm --needed base-devel namcap xorg-server-xvfb xorg-xwininfo xorg-xwd gtk3 alsa-lib pipewire dbus-glib hicolor-icon-theme freetype2 wayland libxkbcommon libxkbcommon-x11 libx11 libglvnd fontconfig && useradd -m builder && chown -R builder:builder /build && cd /build && su builder -c "makepkg --syncdeps --noconfirm" && namcap *.pkg.tar.zst && pacman -U --noconfirm *.pkg.tar.zst && timeout 30s xvfb-run -a bash /tmp/xvfb-launch-check.sh arch && pacman -Rns --noconfirm patina-player-bin && ! command -v patina-player-native && echo "makepkg, namcap, first frame, uninstall passed"' \
  > "$PROOF/arch-makepkg-install.log" 2>&1 || arch_status=$?
# The rootless container's builder UID maps to a subordinate host UID. Restore
# ownership before the task-created temporary directory is removed by the trap.
podman unshare chown -R 0:0 "$makepkg_dir"
cat "$PROOF/arch-makepkg-install.log"
((arch_status == 0)) || matrix_status=1

if ((matrix_status != 0)); then
  echo "Install matrix had failures. Logs: $PROOF" >&2
  exit 1
fi
echo "Install matrix passed. Logs: $PROOF"

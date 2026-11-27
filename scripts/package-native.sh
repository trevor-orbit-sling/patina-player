#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${1:-$(sed -n 's/^version = "\([^"]*\)"$/\1/p' "$ROOT/Cargo.toml" | head -n1)}"
arch="${2:-$(uname -m)}"
case "$arch" in
  x86_64) deb_arch=amd64 ;;
  aarch64) deb_arch=arm64 ;;
  *) echo "Unsupported package architecture: $arch" >&2; exit 2 ;;
esac
[[ "$arch" == "$(uname -m)" ]] || { echo "Run packaging on a native $arch host" >&2; exit 2; }
cd "$ROOT"

if [[ "${PATINA_SKIP_NATIVE_BUILD:-0}" != 1 ]]; then
  ./scripts/build-native-release.sh
fi
mkdir -p target/debian
cargo deb -o "target/debian/patina-player_${VERSION}_${deb_arch}.deb" -p patina-player-native --no-build --no-strip
mkdir -p target/generate-rpm
# RPM versions cannot contain "-"; a pre-release such as 0.1.0-rc1 becomes 0.1.0~rc1,
# which also sorts before the final 0.1.0.
rpm_version="${VERSION//-/\~}"
(cd app-native && cargo generate-rpm --arch "$arch" --auto-req find-requires --set-metadata "version = \"$rpm_version\"" --output "../target/generate-rpm/patina-player-native-${VERSION}-1.${arch}.rpm")

APPDIR="$ROOT/target/AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/metainfo" "$APPDIR/usr/share/icons/hicolor/128x128/apps" "$APPDIR/usr/share/licenses/patina-player-native"
install -m755 target/release/patina-player-native "$APPDIR/usr/bin/patina-player-native"
install -m755 packaging/AppRun "$APPDIR/AppRun"
install -m644 packaging/patina-player.desktop "$APPDIR/usr/share/applications/io.github.trevororbitsling.PatinaPlayer.desktop"
install -m644 packaging/io.github.trevororbitsling.PatinaPlayer.metainfo.xml "$APPDIR/usr/share/metainfo/io.github.trevororbitsling.PatinaPlayer.metainfo.xml"
install -Dm644 app/src-tauri/icons/32x32.png "$APPDIR/usr/share/icons/hicolor/32x32/apps/io.github.trevororbitsling.PatinaPlayer.png"
install -Dm644 app/src-tauri/icons/128x128.png "$APPDIR/usr/share/icons/hicolor/128x128/apps/io.github.trevororbitsling.PatinaPlayer.png"
install -Dm644 app/src-tauri/icons/128x128@2x.png "$APPDIR/usr/share/icons/hicolor/256x256/apps/io.github.trevororbitsling.PatinaPlayer.png"
install -Dm644 app/src-tauri/icons/icon.png "$APPDIR/usr/share/icons/hicolor/512x512/apps/io.github.trevororbitsling.PatinaPlayer.png"
install -m644 LICENSE "$APPDIR/usr/share/licenses/patina-player-native/LICENSE"
ln -sf usr/share/applications/io.github.trevororbitsling.PatinaPlayer.desktop "$APPDIR/io.github.trevororbitsling.PatinaPlayer.desktop"
ln -sf usr/share/icons/hicolor/256x256/apps/io.github.trevororbitsling.PatinaPlayer.png "$APPDIR/io.github.trevororbitsling.PatinaPlayer.png"

OUT="$ROOT/target/patina-player-${VERSION}-${arch}.AppImage"
if [[ -x "$ROOT/target/appimagetool-${arch}.AppImage" ]]; then
  ARCH="$arch" APPIMAGE_EXTRACT_AND_RUN=1 "$ROOT/target/appimagetool-${arch}.AppImage" "$APPDIR" "$OUT"
elif command -v appimagetool >/dev/null 2>&1; then
  ARCH="$arch" appimagetool "$APPDIR" "$OUT"
elif command -v linuxdeploy >/dev/null 2>&1; then
  ARCH="$arch" linuxdeploy --appdir "$APPDIR" --output appimage --output-file "$OUT"
else
  echo 'Install appimagetool or linuxdeploy to build AppImage' >&2
  exit 1
fi

#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${1:-$(sed -n 's/^version = "\([^"]*\)"$/\1/p' "$ROOT/Cargo.toml" | head -n1)}"
cd "$ROOT"

if [[ "${PATINA_SKIP_NATIVE_BUILD:-0}" != 1 ]]; then
  ./scripts/build-native-release.sh
fi
cargo deb -p patina-player-native --no-build --no-strip
mkdir -p target/generate-rpm
(cd app-native && cargo generate-rpm --auto-req builtin --output "../target/generate-rpm/patina-player-native-${VERSION}-1.x86_64.rpm")

APPDIR="$ROOT/target/AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/metainfo" "$APPDIR/usr/share/icons/hicolor/128x128/apps" "$APPDIR/usr/share/licenses/patina-player-native"
install -m755 target/release/patina-player-native "$APPDIR/usr/bin/patina-player-native"
install -m755 packaging/AppRun "$APPDIR/AppRun"
install -m644 packaging/patina-player.desktop "$APPDIR/usr/share/applications/io.github.trevororbitsling.PatinaPlayer.desktop"
install -m644 packaging/io.github.trevororbitsling.PatinaPlayer.metainfo.xml "$APPDIR/usr/share/metainfo/io.github.trevororbitsling.PatinaPlayer.metainfo.xml"
install -m644 app/src-tauri/icons/icon.png "$APPDIR/usr/share/icons/hicolor/128x128/apps/io.github.trevororbitsling.PatinaPlayer.png"
install -m644 LICENSE "$APPDIR/usr/share/licenses/patina-player-native/LICENSE"
ln -sf usr/share/applications/io.github.trevororbitsling.PatinaPlayer.desktop "$APPDIR/io.github.trevororbitsling.PatinaPlayer.desktop"
ln -sf usr/share/icons/hicolor/128x128/apps/io.github.trevororbitsling.PatinaPlayer.png "$APPDIR/io.github.trevororbitsling.PatinaPlayer.png"

OUT="$ROOT/target/patina-player-${VERSION}-x86_64.AppImage"
if [[ -x "$ROOT/target/appimagetool-x86_64.AppImage" ]]; then
  ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$ROOT/target/appimagetool-x86_64.AppImage" "$APPDIR" "$OUT"
elif command -v appimagetool >/dev/null 2>&1; then
  ARCH=x86_64 appimagetool "$APPDIR" "$OUT"
elif command -v linuxdeploy >/dev/null 2>&1; then
  ARCH=x86_64 linuxdeploy --appdir "$APPDIR" --output appimage --output-file "$OUT"
else
  echo 'Install appimagetool or linuxdeploy to build AppImage' >&2
  exit 1
fi

#!/usr/bin/env bash
# Build Patina Player.app and its disk image from an arm64 and an x86_64 executable. Runs on macOS only.
#
# Without signing variables the app is ad-hoc signed, which Apple silicon needs to start it at all.
# With them it is signed with a Developer ID, and notarised when the App Store Connect key is also set:
#   APPLE_CERTIFICATE            base64 of the Developer ID Application .p12
#   APPLE_CERTIFICATE_PASSWORD   its password
#   APPLE_API_KEY                contents of the App Store Connect .p8 key
#   APPLE_API_KEY_ID, APPLE_API_ISSUER
set -euo pipefail

version=${1:?usage: package-macos.sh VERSION ARM64_EXE X86_64_EXE OUTPUT_DIR}
arm=${2:?arm64 executable required}
intel=${3:?x86_64 executable required}
out=${4:?output directory required}
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=packaging/macos/minimum-version.env
source "$root/packaging/macos/minimum-version.env"

work="$(mktemp -d "${RUNNER_TEMP:-/tmp}/patina-macos.XXXXXX")"
keychain="$work/signing.keychain-db"
cleanup() {
  if [[ -f "$keychain" ]]; then security delete-keychain "$keychain" || true; fi
  rm -rf -- "$work"
}
trap cleanup EXIT

app="$work/image/Patina Player.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources" "$out"
lipo -create "$arm" "$intel" -output "$contents/MacOS/patina-player-native"
chmod 755 "$contents/MacOS/patina-player-native"
lipo "$contents/MacOS/patina-player-native" -verify_arch arm64 x86_64
# Finder accepts only numbers, so 0.2.0-rc1 shows as 0.2.0 there. The file name keeps the full version.
sed -e "s/@VERSION@/${version%%-*}/g" -e "s/@MINIMUM_MACOS@/$MACOSX_DEPLOYMENT_TARGET/g" \
  "$root/packaging/macos/Info.plist" >"$contents/Info.plist"
plutil -lint "$contents/Info.plist"
cp "$root/packaging/icons/icon.icns" "$contents/Resources/icon.icns"
cp "$root/LICENSE" "$contents/Resources/LICENSE.txt"
cp "$root/THIRD-PARTY-NOTICES.md" "$contents/Resources/THIRD-PARTY-NOTICES.txt"
cp -R "$root/crates/pp-ui/assets/font-licenses" "$contents/Resources/font-licenses"

# Only system libraries are available on someone else's Mac.
foreign="$(otool -L "$contents/MacOS/patina-player-native" | awk '/^\t/ { print $1 }' \
  | grep -Ev '^(/usr/lib/|/System/Library/)' || true)"
if [[ -n "$foreign" ]]; then
  echo "The app links libraries that macOS does not provide:" >&2
  echo "$foreign" >&2
  exit 1
fi

identity=-
if [[ -n "${APPLE_CERTIFICATE:-}" ]]; then
  : "${APPLE_CERTIFICATE_PASSWORD:?APPLE_CERTIFICATE needs APPLE_CERTIFICATE_PASSWORD}"
  password="$(uuidgen)"
  security create-keychain -p "$password" "$keychain"
  security set-keychain-settings -lut 3600 "$keychain"
  security unlock-keychain -p "$password" "$keychain"
  (umask 077 && printf '%s' "$APPLE_CERTIFICATE" | base64 --decode >"$work/certificate.p12")
  security import "$work/certificate.p12" -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
  rm -f "$work/certificate.p12"
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
  identity="$(security find-identity -v -p codesigning "$keychain" \
    | sed -n 's/.*"\(Developer ID Application: .*\)"$/\1/p' | head -n1)"
  [[ -n "$identity" ]] || { echo "APPLE_CERTIFICATE has no valid Developer ID Application identity" >&2; exit 1; }
  # codesign builds the certificate chain from the search list; delete-keychain takes it out again.
  existing=()
  while IFS= read -r line; do existing+=("$line"); done \
    < <(security list-keychains -d user | sed 's/^ *"//; s/"$//')
  security list-keychains -d user -s "$keychain" ${existing[@]+"${existing[@]}"}
  codesign --force --options runtime --timestamp --keychain "$keychain" --sign "$identity" "$app"
else
  echo "No signing certificate: using an ad-hoc signature."
  codesign --force --sign - "$app"
fi
codesign --verify --strict --verbose=2 "$app"

ln -s /Applications "$work/image/Applications"
dmg="$out/patina-player-$version-macos-universal.dmg"
# hdiutil now and then reports "Resource busy" on hosted runners.
for attempt in 1 2 3 4 5; do
  if hdiutil create -volname "Patina Player" -srcfolder "$work/image" -fs HFS+ -format UDZO -ov "$dmg"; then break; fi
  ((attempt < 5)) || exit 1
  sleep 5
done

if [[ "$identity" != - ]]; then
  codesign --force --timestamp --keychain "$keychain" --sign "$identity" "$dmg"
  if [[ -n "${APPLE_API_KEY:-}" ]]; then
    : "${APPLE_API_KEY_ID:?APPLE_API_KEY needs APPLE_API_KEY_ID}" "${APPLE_API_ISSUER:?APPLE_API_KEY needs APPLE_API_ISSUER}"
    (umask 077 && printf '%s\n' "$APPLE_API_KEY" >"$work/notary.p8")
    xcrun notarytool submit "$dmg" --key "$work/notary.p8" --key-id "$APPLE_API_KEY_ID" \
      --issuer "$APPLE_API_ISSUER" --wait --timeout 30m
    # Fails unless Apple accepted the submission.
    xcrun stapler staple "$dmg"
  else
    echo "No App Store Connect key: signed but not notarised, so Gatekeeper will still warn."
  fi
fi
echo "Built $dmg"

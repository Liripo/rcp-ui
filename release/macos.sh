#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
version=$(plutil -extract version raw -o - nsh.json)
arch=${1:-$(uname -m)}
case "$arch" in
  arm64) platform=macos-arm64 ;;
  x86_64) platform=macos-x64 ;;
  universal) platform=macos-universal ;;
  *) exit 2 ;;
esac
identity=${RCP_UI_MACOS_SIGN_IDENTITY:--}
notary_profile=${RCP_UI_MACOS_NOTARY_PROFILE:-}
if [ -n "$notary_profile" ] && [ "$identity" = - ]; then
  printf '%s\n' 'Notarization requires RCP_UI_MACOS_SIGN_IDENTITY to be a Developer ID Application identity.' >&2
  exit 2
fi

nsh package --target macos --arch "$arch" --out dist --sign "$identity"
app="dist/RCP UI.app"
staging=$(mktemp -d 'dist/.rcp-ui-dmg.XXXXXX')
trap 'rm -rf "$staging"' 0
trap 'exit 1' 1 2 15

entitlements="$staging/entitlements.plist"
codesign --display --xml --entitlements - "$app" > "$entitlements"
executable=$(plutil -extract CFBundleExecutable raw -o - "$app/Contents/Info.plist")
/usr/bin/strip -S -x "$app/Contents/MacOS/$executable"
licenses="$app/Contents/Resources/ThirdParty"
mkdir -p "$licenses"
cp src/ui/vendor/LICENSE src/ui/vendor/LICENSE-APACHE src/ui/vendor/NOTICE "$licenses/"

set -- --force --sign "$identity" --preserve-metadata=identifier,entitlements,flags
if [ -s "$entitlements" ]; then
  set -- "$@" --entitlements "$entitlements"
fi
if [ "$identity" != - ]; then
  set -- "$@" --options runtime --timestamp
fi
codesign "$@" "$app"
codesign --verify --deep --strict "$app"

image="$staging/image"
mkdir "$image"
ditto "$app" "$image/RCP UI.app"
ln -s /Applications "$image/Applications"
dmg="$staging/rcp-ui-$version-$platform.dmg"
hdiutil create -volname 'RCP UI' -srcfolder "$image" -format UDZO "$dmg"
if [ "$identity" != - ]; then
  codesign --sign "$identity" --timestamp "$dmg"
  codesign --verify --strict "$dmg"
fi
if [ -n "$notary_profile" ]; then
  notarization=$(xcrun notarytool submit "$dmg" --keychain-profile "$notary_profile" --wait --output-format json)
  status=$(printf '%s\n' "$notarization" | plutil -extract status raw -o - -)
  if [ "$status" != Accepted ]; then
    printf '%s\n' "$notarization" >&2
    exit 1
  fi
  xcrun stapler staple "$dmg"
  xcrun stapler validate "$dmg"
fi
hdiutil verify "$dmg"
mv -f "$dmg" "dist/"

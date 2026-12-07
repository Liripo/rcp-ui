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
nsh package --target macos --arch "$arch" --out dist
app="dist/RCP UI.app"
licenses="$app/Contents/Resources/ThirdParty"
mkdir -p "$licenses"
cp src/ui/vendor/LICENSE src/ui/vendor/LICENSE-APACHE src/ui/vendor/NOTICE "$licenses/"
codesign --force --sign - --preserve-metadata=identifier,entitlements,flags "$app"
codesign --verify --strict "$app"
staging=$(mktemp -d "${TMPDIR:-/tmp}/rcp-ui-dmg.XXXXXX")
trap 'rm -rf "$staging"' 0
trap 'exit 1' 1 2 15
ditto "$app" "$staging/RCP UI.app"
ln -s /Applications "$staging/Applications"
dmg="dist/rcp-ui-$version-$platform.dmg"
hdiutil create -volname 'RCP UI' -srcfolder "$staging" -ov -format UDZO "$dmg"
hdiutil verify "$dmg"

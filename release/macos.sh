#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
version=$(plutil -extract version raw -o - nsh.json)
arch=${1:-$(uname -m)}
case "$arch" in arm64|x86_64|universal) ;; *) exit 2 ;; esac
nsh package --target macos --arch "$arch" --out dist
app="dist/RCP UI.app"
licenses="$app/Contents/Resources/ThirdParty"
mkdir -p "$licenses"
cp src/ui/vendor/LICENSE src/ui/vendor/LICENSE-APACHE src/ui/vendor/NOTICE "$licenses/"
codesign --force --sign - --preserve-metadata=identifier,entitlements,flags "$app"
codesign --verify --strict "$app"
pkgbuild --component "$app" --install-location /Applications \
  --identifier io.github.liripo.rcp-ui.pkg --version "$version" \
  "dist/rcp-ui-$version-macos-$arch.pkg"
pkgutil --payload-files "dist/rcp-ui-$version-macos-$arch.pkg" | grep -q 'RCP UI.app/Contents/MacOS/'

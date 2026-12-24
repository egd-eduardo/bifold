#!/bin/sh
# Build Bifold.app and a disk image in dist/.
# SIGN_ID="Developer ID Application: …" signs for distribution; the default is an ad-hoc signature.
set -e
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP=dist/Bifold.app
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export MACOSX_DEPLOYMENT_TARGET=13.0
# Keep the builder's folder names out of the published binary.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$PWD=/bifold$(printf '\037')--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"

cargo build --release --locked -p bifold-ffi
(cd macos && swift build -c release -Xswiftc -file-prefix-map -Xswiftc "$(cd .. && pwd)=/bifold" --product Bifold)
swift scripts/icon.swift "$WORK/Bifold.iconset"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$(cd macos && swift build -c release --show-bin-path)/Bifold" "$APP/Contents/MacOS/Bifold"
strip -x "$APP/Contents/MacOS/Bifold"
iconutil -c icns "$WORK/Bifold.iconset" -o "$APP/Contents/Resources/Bifold.icns"
cp LICENSE THIRD-PARTY-NOTICES.md "$APP/Contents/Resources/"
cat > "$APP/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Bifold</string>
<key>CFBundleDisplayName</key><string>Bifold</string>
<key>CFBundleIdentifier</key><string>io.github.egd-eduardo.bifold</string>
<key>CFBundleExecutable</key><string>Bifold</string>
<key>CFBundleIconFile</key><string>Bifold</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$VERSION</string>
<key>CFBundleVersion</key><string>$VERSION</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSPrincipalClass</key><string>NSApplication</string>
<key>NSHumanReadableCopyright</key><string>Open source under the Apache License 2.0</string>
<key>CFBundleDocumentTypes</key><array><dict>
<key>CFBundleTypeName</key><string>Folder</string><key>CFBundleTypeRole</key><string>Viewer</string>
<key>LSHandlerRank</key><string>Alternate</string><key>LSItemContentTypes</key><array><string>public.folder</string></array>
</dict></array>
</dict></plist>
P
plutil -lint -s "$APP/Contents/Info.plist"
if [ -n "$SIGN_ID" ]; then
    codesign --force --options runtime --timestamp --sign "$SIGN_ID" "$APP"
else
    codesign --force --sign - "$APP"
fi
if strings -a "$APP/Contents/MacOS/Bifold" | grep -q "$HOME"; then echo "The binary contains private paths" >&2; exit 1; fi
codesign --verify --strict "$APP"

mkdir "$WORK/dmg"
cp -R "$APP" "$WORK/dmg/"
ln -s /Applications "$WORK/dmg/Applications"
DMG="dist/Bifold-$VERSION-macos-arm64.dmg"
rm -f "$DMG"
hdiutil create -quiet -volname "Bifold $VERSION" -srcfolder "$WORK/dmg" -format ULFO -ov "$DMG"
(cd dist && shasum -a 256 "$(basename "$DMG")" > "$(basename "$DMG").sha256")
du -sh "$APP" "$DMG"

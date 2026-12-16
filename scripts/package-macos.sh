#!/bin/bash
# Builds target/packages/Hanasu-macOS-arm64.dmg from a release build on an Apple Silicon Mac.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\([0-9.]*\)"$/\1/p' Cargo.toml)
target_dir=${CARGO_TARGET_DIR:-target}
binary=${1:-$target_dir/release/hanasu-dictation}
minimum=${MACOSX_DEPLOYMENT_TARGET:-13.0}
packages="$target_dir/packages"
[[ $(lipo -archs "$binary") == arm64 ]]

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
app="$stage/dmg/Hanasu.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$packages"
install -m 755 "$binary" "$app/Contents/MacOS/Hanasu"
strip -x "$app/Contents/MacOS/Hanasu"
cp LICENSE NOTICE.md THIRD-PARTY-LICENSES.txt ui/fonts/*-OFL.txt "$app/Contents/Resources/"

iconset="$stage/hanasu.iconset"
mkdir "$iconset"
for size in 16 32 128 256 512; do
  sips -z $size $size assets/hanasu.png --out "$iconset/icon_${size}x$size.png" > /dev/null
  double=$((size * 2))
  sips -z $double $double assets/hanasu.png --out "$iconset/icon_${size}x$size@2x.png" > /dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/hanasu.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Hanasu</string>
    <key>CFBundleDisplayName</key><string>Hanasu</string>
    <key>CFBundleIdentifier</key><string>com.mantakamahir.hanasu</string>
    <key>CFBundleExecutable</key><string>Hanasu</string>
    <key>CFBundleIconFile</key><string>hanasu</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>$minimum</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSMicrophoneUsageDescription</key><string>Hanasu records your voice while you dictate and turns it into text.</string>
    <key>NSAudioCaptureUsageDescription</key><string>Hanasu records the other people on a call when you record a meeting.</string>
    <key>NSHumanReadableCopyright</key><string>MIT License</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"

# Apple Silicon refuses unsigned code. "-" is an ad-hoc signature, not a verified developer.
codesign --force --sign "${HANASU_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict "$app"

ln -s /Applications "$stage/dmg/Applications"
hdiutil create -quiet -ov -volname Hanasu -fs HFS+ -format UDZO \
  -srcfolder "$stage/dmg" "$packages/Hanasu-macOS-arm64.dmg"
(cd "$packages" && shasum -a 256 Hanasu-macOS-arm64.dmg > Hanasu-macOS-arm64.dmg.sha256)

#!/usr/bin/env bash
# Builds target/release-kit/gleanit-<version>-macos.dmg on a Mac: GleanIt.app (arm64 + x86_64, ad-hoc signed) beside a
# shortcut to /Applications. glit, two links to it and the web console live in GleanIt.app/Contents/Resources/bin.
# The image stays within 10,000,000 bytes.
# Needs Xcode, rustup and surfaces/web/dist, which is built beforehand on any machine with Node.js.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
version=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[ -f surfaces/web/dist/index.html ] || { echo "surfaces/web/dist is missing: run npm ci && npm run build in surfaces/web" >&2; exit 1; }
export PATH="$HOME/.cargo/bin:$PATH" MACOSX_DEPLOYMENT_TARGET=14.0

for arch in aarch64 x86_64; do
  rustup target add "$arch-apple-darwin" >/dev/null
  cargo build --release --locked --target "$arch-apple-darwin" \
    -p gleanit-daemon --bin glit
done
(cd surfaces/macos && swift build -c release --arch arm64 --arch x86_64)

stage=$root/target/macos-stage
app=$stage/GleanIt.app
bin=$app/Contents/Resources/bin
rm -rf "$stage"
mkdir -p "$app/Contents/MacOS" "$bin" "$root/target/release-kit"
cp "$(cd surfaces/macos && swift build -c release --arch arm64 --arch x86_64 --show-bin-path)/GleanItMac" "$app/Contents/MacOS/GleanIt"
lipo -create -output "$bin/glit" target/aarch64-apple-darwin/release/glit target/x86_64-apple-darwin/release/glit
for name in gleanitd gleanit-sandbox-exec; do ln -s glit "$bin/$name"; done
cp -R surfaces/web/dist "$bin/web"
cp LICENSE "$app/Contents/Resources/LICENSE"

icons=$stage/gleanit.iconset
mkdir -p "$icons"
png() { echo "surfaces/linux/resources/icons/hicolor/$1x$1/apps/org.gleanit.Desktop.png"; }
for size in 16 32 128 256; do
  cp "$(png "$size")" "$icons/icon_${size}x$size.png"
  cp "$(png $((size * 2)))" "$icons/icon_${size}x$size@2x.png"
done
cp "$(png 512)" "$icons/icon_512x512.png"
iconutil -c icns -o "$app/Contents/Resources/gleanit.icns" "$icons"
rm -rf "$icons"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>org.gleanit.mac</string>
  <key>CFBundleName</key><string>GleanIt</string>
  <key>CFBundleExecutable</key><string>GleanIt</string>
  <key>CFBundleIconFile</key><string>gleanit</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleDevelopmentRegion</key><string>zh-Hans</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$bin/glit"
codesign --force --sign - "$app"
codesign --verify --strict "$app"

ln -s /Applications "$stage/Applications"
dmg=$root/target/release-kit/gleanit-$version-macos.dmg
rm -f "$dmg"
# Two steps: compressing while creating leaves up to 1 MB of unused gaps in the image, a different amount each time.
plain=$root/target/macos-plain.dmg
hdiutil create -volname GleanIt -srcfolder "$stage" -format UDRO -fs HFS+ -ov "$plain" >/dev/null
hdiutil convert "$plain" -format ULMO -o "$dmg" >/dev/null
rm -f "$plain"
rm -rf "$stage"
ls -l "$dmg"
[ "$(stat -f %z "$dmg")" -le 10000000 ] || { echo "the image is larger than 10,000,000 bytes" >&2; exit 1; }

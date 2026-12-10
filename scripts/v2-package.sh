#!/bin/sh
# Builds the RTI v2 engine and menubar app, assembles "RTI v2.app" and wraps
# it in build/v2/RTI-v2.dmg (open it, drag the app to Applications). The app
# finds the engine inside its own bundle. Ad-hoc signed, so the first launch
# needs right-click > Open.
set -e
cd "$(dirname "$0")/.."
(cd engine && cargo build --release --locked)
(cd mac && swift build -c release)
APP="build/v2/RTI v2.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "mac/.build/release/RTIv2" "$APP/Contents/MacOS/RTIv2"
cp engine/target/release/rti "$APP/Contents/Resources/rti"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>RTI v2</string>
  <key>CFBundleIdentifier</key><string>com.tristan.rti.v2</string>
  <key>CFBundleExecutable</key><string>RTIv2</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "$APP" 2>/dev/null || true
du -sh "$APP"
STAGE=build/v2/dmg
rm -rf "$STAGE" build/v2/RTI-v2.dmg
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "RTI v2" -srcfolder "$STAGE" -format UDZO build/v2/RTI-v2.dmg
rm -rf "$STAGE"
echo "built $APP and build/v2/RTI-v2.dmg"

#!/bin/sh
# Builds xof5minuteclips.app, which you can double-click or keep in the Dock.
set -e
cd "$(dirname "$0")"
cargo build --release
rm -rf xof5minuteclips.app
mkdir -p xof5minuteclips.app/Contents/MacOS
cp target/release/xof5minuteclips xof5minuteclips.app/Contents/MacOS/xof5minuteclips
cat > xof5minuteclips.app/Contents/Info.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>xof5minuteclips</string>
    <key>CFBundleExecutable</key><string>xof5minuteclips</string>
    <key>CFBundleIdentifier</key><string>io.github.xof5minuteclips</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>1.0.0</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
echo "Built xof5minuteclips.app"

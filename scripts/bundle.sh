#!/bin/sh
# Builds Brickstorm.app and zips it, as target/Brickstorm.zip. Needs a Mac.
set -eu
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/brick-app/Cargo.toml)
cargo build --release -p brick-app

app=target/Brickstorm.app
rm -rf "$app" target/Brickstorm.zip
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/brickstorm "$app/Contents/MacOS/"
# The only files that are not built into the game.
cp -R assets/sounds "$app/Contents/Resources/"
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>brickstorm</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundleIconName</key><string>AppIcon</string>
    <key>CFBundleIdentifier</key><string>io.github.prodbyeagle.brickstorm</string>
    <key>CFBundleName</key><string>Brickstorm</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>26.0</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint -s "$app/Contents/Info.plist"

# The icon is an Icon Composer file. actool writes nothing and says nothing if it cannot find it.
xcrun actool assets/AppIcon.icon --compile "$app/Contents/Resources" --app-icon AppIcon \
    --platform macosx --minimum-deployment-target 26.0 \
    --output-partial-info-plist target/AppIcon.plist --errors --warnings >/dev/null
test -f "$app/Contents/Resources/Assets.car"

# Signed for nobody, which Apple silicon needs to run it at all. It is not notarized.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" target/Brickstorm.zip
echo "ok: $app, version $version"

#!/bin/sh
# Builds the app and zips it into target/. Needs a Mac.
#   scripts/bundle.sh [release|nightly|dev]
# Each has its own name and icon color, so that all three can be installed. They share the saves.
# `dev` keeps the debug assertions.
set -eu
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/brick-app/Cargo.toml)
channel=${1:-release}
case $channel in
release) name="Brickstorm" file="Brickstorm" id="" color="" profile=release ;;
nightly) name="Brickstorm Nightly" file="Brickstorm-Nightly" id=.nightly profile=release
    color="srgb:0.17000,0.11000,0.30000,1.00000" ;;
dev) name="Brickstorm Dev" file="Brickstorm-Dev" id=.dev profile=dev
    color="srgb:0.34000,0.09000,0.08000,1.00000" ;;
*)
    echo "usage: scripts/bundle.sh [release|nightly|dev]" >&2
    exit 1
    ;;
esac
cargo build --profile "$profile" -p brick-app
# Cargo puts the `dev` profile into `debug`.
[ "$profile" = dev ] && built=target/debug || built=target/release

app="target/$name.app"
rm -rf "$app" "target/$file.zip" target/icon
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$built/brickstorm" "$app/Contents/MacOS/"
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
    <key>CFBundleIdentifier</key><string>io.github.prodbyeagle.brickstorm$id</string>
    <key>CFBundleName</key><string>$name</string>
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
mkdir -p target/icon
cp -R assets/AppIcon.icon target/icon/
if [ -n "$color" ]; then
    sed -i '' "s/\"automatic-gradient\" : \"[^\"]*\"/\"automatic-gradient\" : \"$color\"/" target/icon/AppIcon.icon/icon.json
fi
xcrun actool target/icon/AppIcon.icon --compile "$app/Contents/Resources" --app-icon AppIcon \
    --platform macosx --minimum-deployment-target 26.0 \
    --output-partial-info-plist target/AppIcon.plist --errors --warnings >/dev/null
test -f "$app/Contents/Resources/Assets.car"

# Signed for nobody, which Apple silicon needs to run it at all. It is not notarized.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" "target/$file.zip"
echo "ok: $app, version $version"

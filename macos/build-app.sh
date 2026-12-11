#!/usr/bin/env bash
# Builds "Claude Usage Tray.app" in ./build. Run it on a Mac with Xcode or the
# Command Line Tools installed (Swift 5.9 or newer).
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE"

swift build -c release
BIN="$(swift build -c release --show-bin-path)/ClaudeUsageTray"
APP="$HERE/build/Claude Usage Tray.app"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/ClaudeUsageTray"
cp "$HERE/Info.plist" "$APP/Contents/Info.plist"

# Ad-hoc signature, so the bundle runs locally. It is not a Developer ID signature:
# a copy downloaded from the internet would still be blocked by Gatekeeper.
codesign --force --sign - "$APP"

echo "Built: $APP"
echo "Install: cp -R \"$APP\" /Applications/"

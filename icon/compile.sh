#!/usr/bin/env bash
# Compile Skills.icon into icon/build/ (Assets.car + Skills.icns), which the
# bundle script copies into the app. Re-run after changing the icon; the
# output is committed so builds don't need Icon Composer's Xcode.
set -euo pipefail
cd "$(dirname "$0")"
ROOT="$(pwd -P)"
if [[ -z "${DEVELOPER_DIR:-}" && -d /Applications/Xcode.app ]]; then
  export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi
rm -rf "$ROOT/build" && mkdir -p "$ROOT/build"
xcrun actool "$ROOT/Skills.icon" --compile "$ROOT/build" \
  --app-icon Skills --platform macosx --target-device mac \
  --minimum-deployment-target 12.0 --enable-on-demand-resources NO \
  --development-region en --output-partial-info-plist "$ROOT/build/partial.plist" >/dev/null
rm "$ROOT/build/partial.plist"
ls "$ROOT/build"

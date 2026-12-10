#!/usr/bin/env bash
# Assemble Skills.app: target/<profile>/bundle/Skills.app
#
#   PROFILE        release (default) or debug
#   BINARY         use this prebuilt binary (e.g. a universal one) instead of building
#   SIGN_IDENTITY  "Developer ID Application: …" to sign for release; ad-hoc when unset
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$(pwd -P)"

BUNDLE_ID="chasegiunta.skills"
FEED_URL="https://github.com/chasegiunta/skills-desk/releases/latest/download/appcast.xml"
SPARKLE_PUBLIC_KEY="O+M7eE8/TF1icFOYuQoRzQO3Mgd2aZ2m4N2dkq2lw60="

PROFILE="${PROFILE:-release}"
if [[ -z "${BINARY:-}" ]]; then
  if [[ "$PROFILE" == "release" ]]; then cargo build --release; else cargo build; fi
  BINARY="$ROOT/target/$PROFILE/skills-desk"
fi

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP="$ROOT/target/$PROFILE/bundle/Skills.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
cp "$BINARY" "$APP/Contents/MacOS/Skills"

# App icon, precompiled from icon/Skills.icon by icon/compile.sh.
cp "$ROOT/icon/build/Assets.car" "$ROOT/icon/build/Skills.icns" "$APP/Contents/Resources/"

# Sparkle, for in-app updates.
"$ROOT/script/fetch-sparkle.sh"
ditto "$ROOT/vendor/Sparkle/Sparkle.framework" "$APP/Contents/Frameworks/Sparkle.framework"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Skills</string>
  <key>CFBundleDisplayName</key><string>Skills</string>
  <key>CFBundleIdentifier</key><string>${BUNDLE_ID}</string>
  <key>CFBundleExecutable</key><string>Skills</string>
  <key>CFBundleIconFile</key><string>Skills</string>
  <key>CFBundleIconName</key><string>Skills</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>SUFeedURL</key><string>${FEED_URL}</string>
  <key>SUPublicEDKey</key><string>${SPARKLE_PUBLIC_KEY}</string>
  <key>SUEnableAutomaticChecks</key><true/>
</dict>
</plist>
PLIST

# Sign inside-out, as Sparkle's docs describe: its helpers, the framework,
# then the app. A Developer ID signature uses the hardened runtime and a
# secure timestamp, which notarization requires.
if [[ -n "${SIGN_IDENTITY:-}" ]]; then
  SIGN=(codesign --force --sign "$SIGN_IDENTITY" --options runtime --timestamp)
else
  SIGN=(codesign --force --sign -)
fi
FW="$APP/Contents/Frameworks/Sparkle.framework/Versions/B"
"${SIGN[@]}" "$FW/XPCServices/Installer.xpc"
"${SIGN[@]}" --preserve-metadata=entitlements "$FW/XPCServices/Downloader.xpc"
"${SIGN[@]}" "$FW/Autoupdate"
"${SIGN[@]}" "$FW/Updater.app"
"${SIGN[@]}" "$APP/Contents/Frameworks/Sparkle.framework"
"${SIGN[@]}" "$APP"
echo "$APP"

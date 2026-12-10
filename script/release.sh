#!/usr/bin/env bash
# Build a release: a signed, notarized dist/Skills-<version>.dmg and the
# Sparkle feed dist/appcast.xml. GitHub Actions runs this on a version tag
# (.github/workflows/release.yml); it also works on either Mac.
#
#   SIGN_IDENTITY     "Developer ID Application: … (TEAMID)"; found in the
#                     keychain automatically when there is exactly one
#   Notarization, one of:
#     NOTARY_PROFILE  a profile saved with `xcrun notarytool store-credentials`
#     NOTARY_KEY, NOTARY_KEY_ID, NOTARY_ISSUER
#                     an App Store Connect API key (.p8 path, key ID, issuer ID)
#     NOTARY_APPLE_ID, NOTARY_PASSWORD
#                     an Apple ID and an app-specific password for it; the team
#                     ID comes from the signing certificate
#   SPARKLE_KEY_FILE  exported Sparkle private key; otherwise the login
#                     keychain's "chasegiunta.skills" key is used
#   UNIVERSAL=1       build for Apple silicon and Intel (needs both rustup targets)
#   SKIP_NOTARIZE=1   for a dry run: sign and package without notarizing
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$(pwd -P)"
REPO="chasegiunta/skills-desk"
SPARKLE_ACCOUNT="chasegiunta.skills"

if [[ -z "${DEVELOPER_DIR:-}" && -d /Applications/Xcode.app ]]; then
  export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
DIST="$ROOT/dist"
DMG="$DIST/Skills-$VERSION.dmg"

if [[ -z "${SIGN_IDENTITY:-}" ]]; then
  IDS=$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | sort -u)
  if [[ $(printf '%s' "$IDS" | grep -c .) -ne 1 ]]; then
    echo "Set SIGN_IDENTITY to your Developer ID Application certificate. Found:" >&2
    printf '  %s\n' "${IDS:-(none)}" >&2
    exit 1
  fi
  SIGN_IDENTITY="$IDS"
fi
echo "Signing as: $SIGN_IDENTITY"

# 1. Build.
if [[ "${UNIVERSAL:-0}" == "1" ]]; then
  cargo build --release --locked --target aarch64-apple-darwin
  cargo build --release --locked --target x86_64-apple-darwin
  mkdir -p "$ROOT/target/universal"
  lipo -create -output "$ROOT/target/universal/skills-desk" \
    "$ROOT/target/aarch64-apple-darwin/release/skills-desk" \
    "$ROOT/target/x86_64-apple-darwin/release/skills-desk"
  BINARY="$ROOT/target/universal/skills-desk"
else
  cargo build --release --locked
  BINARY="$ROOT/target/release/skills-desk"
fi

# 2. Bundle and sign the app.
PROFILE=release BINARY="$BINARY" SIGN_IDENTITY="$SIGN_IDENTITY" "$ROOT/script/bundle-macos.sh" >/dev/null
APP="$ROOT/target/release/bundle/Skills.app"
codesign --verify --deep --strict "$APP"

# 3. Disk image with an Applications shortcut, signed.
rm -rf "$DIST" && mkdir -p "$DIST"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/Skills.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Skills" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
codesign --force --sign "$SIGN_IDENTITY" --timestamp "$DMG"

# 4. Notarize and staple, so Gatekeeper opens it even offline.
if [[ "${SKIP_NOTARIZE:-0}" == "1" ]]; then
  echo "Skipping notarization (dry run)"
else
  if [[ -n "${NOTARY_PROFILE:-}" ]]; then
    AUTH=(--keychain-profile "$NOTARY_PROFILE")
  elif [[ -n "${NOTARY_KEY:-}" ]]; then
    AUTH=(--key "$NOTARY_KEY" --key-id "${NOTARY_KEY_ID:?}" --issuer "${NOTARY_ISSUER:?}")
  elif [[ -n "${NOTARY_APPLE_ID:-}" ]]; then
    TEAM_ID=$(printf '%s' "$SIGN_IDENTITY" | sed -n 's/.*(\([A-Z0-9]*\))$/\1/p')
    AUTH=(--apple-id "$NOTARY_APPLE_ID" --password "${NOTARY_PASSWORD:?}" --team-id "${TEAM_ID:?}")
  else
    echo "Set NOTARY_PROFILE; or NOTARY_KEY, NOTARY_KEY_ID and NOTARY_ISSUER;" >&2
    echo "or NOTARY_APPLE_ID and NOTARY_PASSWORD." >&2
    exit 1
  fi
  xcrun notarytool submit "$DMG" "${AUTH[@]}" --wait
  xcrun stapler staple "$DMG"
  spctl --assess --type open --context context:primary-signature --verbose "$DMG"
fi

# 5. Sparkle feed: one item, signed with the update key, pointing at this
#    release's DMG on GitHub.
FEED_SRC="$(mktemp -d)"
cp "$DMG" "$FEED_SRC/"
if [[ -n "${SPARKLE_KEY_FILE:-}" ]]; then
  KEY=(--ed-key-file "$SPARKLE_KEY_FILE")
else
  KEY=(--account "$SPARKLE_ACCOUNT")
fi
"$ROOT/script/fetch-sparkle.sh"
"$ROOT/vendor/Sparkle/bin/generate_appcast" "${KEY[@]}" \
  --download-url-prefix "https://github.com/$REPO/releases/download/v$VERSION/" \
  --full-release-notes-url "https://github.com/$REPO/releases/tag/v$VERSION" \
  --link "https://github.com/$REPO" \
  -o "$DIST/appcast.xml" "$FEED_SRC"
rm -rf "$FEED_SRC"

shasum -a 256 "$DMG" | awk '{print $1}' > "$DMG.sha256"
echo "Built $DMG ($(cat "$DMG.sha256"))"
echo "Feed  $DIST/appcast.xml"

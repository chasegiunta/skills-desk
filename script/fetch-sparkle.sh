#!/usr/bin/env bash
# Download the pinned Sparkle release into vendor/Sparkle (verified, not committed).
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="2.10.1"
SHA256="1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27"
DEST="vendor/Sparkle"

if [[ -f "$DEST/.version" && "$(cat "$DEST/.version")" == "$VERSION" ]]; then
  exit 0
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
URL="https://github.com/sparkle-project/Sparkle/releases/download/$VERSION/Sparkle-$VERSION.tar.xz"
echo "Fetching Sparkle $VERSION"
curl -fsSL "$URL" -o "$TMP/sparkle.tar.xz"
echo "$SHA256  $TMP/sparkle.tar.xz" | shasum -a 256 -c - >/dev/null
mkdir -p "$TMP/x"
tar -xJf "$TMP/sparkle.tar.xz" -C "$TMP/x"
rm -rf "$DEST"
mkdir -p "$DEST"
cp -R "$TMP/x/Sparkle.framework" "$DEST/"
cp -R "$TMP/x/bin" "$DEST/"
echo "$VERSION" > "$DEST/.version"
echo "Sparkle $VERSION in $DEST"

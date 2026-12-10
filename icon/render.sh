#!/usr/bin/env bash
# Render Skills.icon the way macOS draws it: render.sh <out-dir> [size]
set -euo pipefail
cd "$(dirname "$0")"
ICTOOL="/Applications/Xcode.app/Contents/Applications/Icon Composer.app/Contents/Executables/ictool"
OUT="${1:-previews}"; SIZE="${2:-512}"
mkdir -p "$OUT"
for r in Default Dark TintedLight TintedDark ClearLight ClearDark; do
  "$ICTOOL" Skills.icon --export-image --output-file "$OUT/$r.png" --platform macOS \
    --rendition "$r" --width "$SIZE" --height "$SIZE" --scale 1 >/dev/null 2>&1 || echo "skip $r"
done

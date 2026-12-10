#!/usr/bin/env bash
# Contact sheet of a render folder on light and dark backdrops: sheet.sh <dir> <out.png>
set -euo pipefail
DIR="$1"; OUT="$2"
row() { magick "$DIR/$1.png" "$DIR/$2.png" "$DIR/$3.png" -background "$4" -gravity center -extent 560x560 +append "$5"; }
row Default TintedLight ClearLight "#ECECEC" "$DIR/_light.png"
row Dark TintedDark ClearDark "#1E1E1E" "$DIR/_dark.png"
magick "$DIR/_light.png" "$DIR/_dark.png" -append "$OUT"

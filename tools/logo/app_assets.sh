#!/bin/bash
# Renders the logo images the app shows into installer/res/logo/ and installer/res/truekeys.ico,
# and writes the README banner (docs/img/truekeys-banner.svg), all from tools/logo/neon-lib.js.
#
# The app draws these pixels 1:1, unscaled, so each image is rendered at every display scale the
# app supports (100 to 200 %). The sizes and backgrounds here must match installer/src/ui/logo.rs.
#
# Needs node, chromium and python3 with Pillow.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
out=$repo/installer/res/logo
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"

node -e '
require(process.argv[1]); const fs = require("fs"), d = process.argv[2];
fs.writeFileSync(d + "/bare.svg", TK.doc(TK.bare({ margin: 26 }), "truekeys"));
// Icons: the margin (cap units) each size needs so no glow touches its edge (tiny sizes blur
// further, in units, than big ones).
for (const m of [13, 14, 18]) fs.writeFileSync(d + `/icon-small-${m}.svg`, TK.doc(TK.capIcon({ sm: true, margin: m }), "truekeys"));
fs.writeFileSync(d + "/icon.svg", TK.doc(TK.capIcon({ margin: 26 }), "truekeys"));
// The README banner: the sign on its tile, switching on with a flicker (CSS inside the SVG).
fs.writeFileSync(process.argv[3] + "/docs/img/truekeys-banner.svg", TK.doc(TK.sign({ animate: true }), "truekeys"));
' "$here/neon-lib.js" "$tmp" "$repo"

# render <svg> <width px> <height px> <background: #rrggbb or transparent> <out.png>
render() {
  local bg=$4 flag=()
  [ "$bg" = transparent ] && flag=(--default-background-color=00000000)
  printf '<!doctype html><body style="margin:0;background:%s"><img src="file://%s" style="display:block;width:%spx;height:%spx"></body>' \
    "$bg" "$tmp/$1" "$2" "$3" > "$tmp/page.html"
  chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 "${flag[@]}" \
    --virtual-time-budget=1500 --window-size="$2,$3" --screenshot="$tmp/shot.png" "file://$tmp/page.html" 2>/dev/null
  python3 - "$tmp/shot.png" "$5" "$bg" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1])
im = im.convert("RGBA" if sys.argv[3] == "transparent" else "RGB")
im.save(sys.argv[2], optimize=True)
PY
}

# In the app the sign has no tile: just the tubes, rendered on the colour behind them so the image
# is opaque and lands pixel for pixel. The tubes' box is 327.3 x 90.48 sign units; 26 units of
# margin hold the glow (it fades out within 19, a little further at the smallest sizes). K is points per sign unit:
#   top bar 0.31 on the bar (#1a1e28), Install tab 1.1 on the page (#12151c).
for s in 100 125 150 175 200; do
  for spec in "bar 0.31 #1a1e28" "install 1.1 #12151c"; do
    set -- $spec
    # Pixel sizes, rounded half up (the same sums as logo.rs' test).
    read -r w h < <(python3 -c "import math; k=$2*$s/100; print(math.floor((327.3+52)*k+0.5), math.floor((90.48+52)*k+0.5))")
    render bare.svg "$w" "$h" "$3" "$out/logo-$1@$s.png"
  done
done

# Icons: the cap alone on transparent (no tile: taskbars come in every colour), filling the
# square with room for its glow. The small cut up to 48 px, the full one above.
for spec in "16 18" "24 14" "32 13" "48 13"; do
  set -- $spec
  render "icon-small-$2.svg" "$1" "$1" transparent "$out/icon-$1.png"
done
for z in 64 128 256; do render icon.svg $z $z transparent "$out/icon-$z.png"; done

python3 - "$out" "$repo/installer/res/truekeys.ico" <<'PY'
import sys
from PIL import Image
sizes = [16, 24, 32, 48, 64, 128, 256]
ims = [Image.open(f"{sys.argv[1]}/icon-{z}.png").convert("RGBA") for z in sizes]
ims[-1].save(sys.argv[2], sizes=[(z, z) for z in sizes], append_images=ims[:-1])
PY
ls -la "$out" "$repo/installer/res/truekeys.ico"

#!/bin/sh
# Every piece into out/pieces. Blender's own chatter goes to out/pieces.log;
# only a failure's tail is shown.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
out="$here/out/pieces"
rm -rf "$out"
mkdir -p "$here/out"
if ! "${BLENDER:-blender}" -b --factory-startup --python-exit-code 1 --python "$here/render.py" -- \
    --out "$out" --mode pieces "$@" > "$here/out/pieces.log" 2>&1; then
  tail -40 "$here/out/pieces.log"
  exit 1
fi
echo "$(ls "$out" | grep -c '\.png$') pieces rendered into $out"

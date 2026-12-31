#!/usr/bin/env bash
# Bake a creature from the source store into the game: unpack its pack (a
# .unitypackage, if it is one) and turn it into one .glb with every sequence,
# its meshes at three levels of detail and each skin's maps; see
# creature_to_glb.py.
#
#   apps/rentearth/bake/creature.sh <name>
#
# Reads apps/rentearth/source/creatures/<name>/creature.json; writes
# apps/rentearth/game/assets/creatures/<name>/. Blender from PATH or BLENDER.
#
# A pack as bought is kept out of git (it is ignored; the game ships what is
# baked from it): put it beside creature.json, which has its sha256, or say
# where it is with RENTEARTH_CREATURE_PACK. CREDITS.md says where it is sold.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
name="${1:?creature name}"
blender="${BLENDER:-$(command -v blender || echo /Applications/Blender.app/Contents/MacOS/Blender)}"
store="$root/apps/rentearth/source/creatures/$name"
work="$root/target/rentearth-creature/$name"
out="$root/apps/rentearth/game/assets/creatures/$name"
[[ -f "$store/creature.json" && -x "$blender" ]] || { echo "creature: need $store/creature.json and Blender" >&2; exit 2; }

field() { python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1])).get(sys.argv[2],""))' "$store/creature.json" "$1"; }
package="$(field package)"
pack="${RENTEARTH_CREATURE_PACK:-$store/$package}"
if [[ -n "$package" ]]; then
    [[ -f "$pack" ]] || { echo "creature: no $pack; see $store/CREDITS.md for where it is sold" >&2; exit 2; }
    sum="$(shasum -a 256 "$pack" | cut -d' ' -f1)"
    [[ "$sum" == "$(field sha256)" ]] || { echo "creature: $pack is not the pack creature.json names (sha256 $sum)" >&2; exit 2; }
fi
rm -rf "$work"
mkdir -p "$work" "$out"
if [[ -n "$package" ]]; then
    python3 -I "$here/unitypackage.py" "$pack" "$work" '*.fbx' '*.tga' '*.png' > "$work/unpack.log"
    tail -1 "$work/unpack.log"
else
    cp -R "$store/." "$work/"
fi
cp "$store/creature.json" "$work/creature.json"
"$blender" -b --factory-startup --python-exit-code 1 -P "$here/creature_to_glb.py" -- "$work" "$out" \
    > "$work/blender.log" 2>&1 || { tail -30 "$work/blender.log" >&2; exit 1; }
grep "^creature_to_glb:" "$work/blender.log" | cut -c1-200
python3 -I "$here/four_weights.py" "$out/creature.glb"
cp "$store/CREDITS.md" "$out/CREDITS.md" 2>/dev/null || true
ls -la "$out"

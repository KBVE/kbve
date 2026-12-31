#!/usr/bin/env bash
# Fit an outfit from the source store to a character and write it for the
# game as pieces, one a slot (gear/<outfit>/<slot>.glb, and gear/<outfit>.json
# saying what each covers): its meshes on the character's skeleton, their maps
# in the shared assets/gear/textures, what it carries measured, and the
# character's hand closed on that.
#
#   apps/rentearth/bake/outfit.sh <outfit> [character]
#   apps/rentearth/bake/outfit.sh soldier_v1
#
# Needs the character's own export (export_fbx.sh) for its body and face, and
# Blender from PATH or BLENDER. No Unreal.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
outfit="${1:?outfit}"
character="${2:-rentearth-technician}"
blender="${BLENDER:-$(command -v blender || echo /Applications/Blender.app/Contents/MacOS/Blender)}"
source="$root/apps/rentearth/source/outfits/$outfit"
fbx="$root/target/rentearth-fbx/$character"
model="$root/apps/rentearth/game/assets/models/$character"
out="$model/gear/$outfit"
shared="$root/apps/rentearth/game/assets/gear/textures"
[[ -d "$source" && -f "$fbx/idle.fbx" && -f "$fbx/face.fbx" && -x "$blender" ]] || {
    echo "outfit: need $source, $fbx/{idle,face}.fbx and Blender" >&2
    exit 2
}

log="$root/target/rentearth-outfit/$outfit.$character.blender.log"
mkdir -p "$(dirname "$log")"
"$blender" -b --python-exit-code 1 -P "$here/outfit_to_glb.py" -- "$source" "$fbx/idle.fbx" "$fbx/face.fbx" "$out" \
    > "$log" 2>&1 || { tail -20 "$log" >&2; exit 1; }
grep "outfit_to_glb" "$log" || true
python3 -I "$here/four_weights.py" "$out"/*.glb
python3 -I "$here/share_textures.py" "$shared" "$out"/*.glb
python3 -I "$here/hand_holds.py" "$model/character.glb" "$out.json"
ls -la "$out"

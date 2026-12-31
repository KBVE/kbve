#!/usr/bin/env bash
# Bake an animation pack, bake/anim_packs/<pack>.txt's sequences put onto a cast's
# skeleton, as game/assets/models/<cast>/packs/<pack>.glb: the skeleton and
# the sequences alone, which the game plays on the character beside its own.
#
#   apps/rentearth/bake/anim_pack.sh <cast> <pack>
#
# Each line of the list is `name=path`, the path under source/animations, of
# a sequence on the mannequin's bones, or `name=fbx:file` for one in Unreal's
# export of the cast (export_fbx.py's UAL_ANIMS), or `name=drive:path` for one
# in the animation archive (RENTEARTH_ANIMATION_ARCHIVE, the external drive's
# kbve-assets/3d/animation by default). A line `@placed` says the pack's
# sequences share one origin and keep their place from it. Needs Unreal's last
# export of the cast in target/rentearth-fbx/<cast> (bake/export_fbx.sh makes it).
# RENTEARTH_BAKE_PREVIEW=1 writes under game/assets/preview/ instead.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
cast="${1:?usage: anim_pack.sh <cast> <pack>}"
pack="${2:?usage: anim_pack.sh <cast> <pack>}"
list="$here/anim_packs/$pack.txt"
fbx="$root/target/rentearth-fbx/$cast"
archive="${RENTEARTH_ANIMATION_ARCHIVE:-/Volumes/Extreme/kbve-assets/3d/animation}"
blender="${BLENDER:-$(command -v blender || echo /Applications/Blender.app/Contents/MacOS/Blender)}"
[[ -f "$list" && -f "$fbx/walk.fbx" && -x "$blender" ]] || { echo "anim_pack: need $list, $fbx/walk.fbx (export_fbx.sh $cast) and Blender" >&2; exit 2; }
out="$root/apps/rentearth/game/assets/models/$cast/packs"
[[ "${RENTEARTH_BAKE_PREVIEW:-0}" == 1 ]] && out="$root/apps/rentearth/game/assets/preview/models/$cast/packs"
mkdir -p "$out"

sequences=()
while IFS= read -r line || [[ -n "$line" ]]; do
    [[ -z "${line// }" || "$line" == \#* ]] && continue
    [[ "$line" == "@placed" ]] && { export RENTEARTH_PACK_PLACED=1; continue; }
    name="${line%%=*}" from="${line#*=}"
    # `fbx:` is one Unreal put on the cast itself, as export_fbx.sh does
    # Quaternius's: the character's own, not borrowed from the mannequin.
    case "$from" in
        fbx:*) path="$fbx/${from#fbx:}"; entry="$name@$path" ;;
        drive:*) path="$archive/${from#drive:}"; entry="$name=$path" ;;
        *) path="$root/apps/rentearth/source/animations/$from"; entry="$name=$path" ;;
    esac
    [[ -f "$path" ]] || { echo "anim_pack: no $path" >&2; exit 2; }
    sequences+=("$entry")
done < "$list"

log="$root/target/rentearth-packs/$cast-$pack.log"
mkdir -p "$(dirname "$log")"
RENTEARTH_ANIM_ONLY=1 "$blender" -b --python-exit-code 1 -P "$here/fbx_to_glb.py" -- \
    "$fbx/face.fbx" "$fbx/textures" "$fbx/hair" "$out/$pack.glb" \
    "pack_skeleton@$fbx/walk.fbx" "${sequences[@]}" > "$log" 2>&1 || { tail -20 "$log" >&2; exit 1; }
grep "fbx_to_glb: wrote pack" "$log"
ls -la "$out/$pack.glb" "$out/$pack.json"

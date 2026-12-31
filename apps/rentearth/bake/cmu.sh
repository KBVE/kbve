#!/usr/bin/env bash
# Retarget the CMU trials an anim pack names onto the UEFN mannequin, ahead of
# anim_pack.sh: each `drive:cmu-mocap/bakes/rentearth/mannequin/<trial>.fbx` entry of
# bake/anim_packs/<pack>.txt is made from cmu-mocap/content/data/<subject>/<trial>.bvh
# in the animation archive by cmu_to_mannequin.py, if it is not there yet.
#
#   apps/rentearth/bake/cmu.sh <pack>
#
# RENTEARTH_CMU_FORCE=1 remakes them all.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
pack="${1:?usage: cmu.sh <pack>}"
list="$here/anim_packs/$pack.txt"
archive="${RENTEARTH_ANIMATION_ARCHIVE:-/Volumes/Extreme/kbve-assets/3d/animation}"
template="$archive/game-animation-sample/fbx/Game/Characters/UEFN_Mannequin/Animations/Idle/M_Relaxed_Stand_Idle_Loop.FBX"
blender="${BLENDER:-$(command -v blender || echo /Applications/Blender.app/Contents/MacOS/Blender)}"
[[ -f "$list" && -f "$template" && -x "$blender" ]] || { echo "cmu: need $list, $template and Blender" >&2; exit 2; }
log="$root/target/rentearth-packs/cmu-$pack.log"
mkdir -p "$(dirname "$log")" "$archive/cmu-mocap/bakes/rentearth/mannequin"
: > "$log"

while IFS= read -r line || [[ -n "$line" ]]; do
    [[ "$line" == *=drive:cmu-mocap/bakes/rentearth/mannequin/* ]] || continue
    out="$archive/${line#*=drive:}"
    trial="$(basename "$out" .fbx)"
    subject="$(printf '%03d' "$((10#${trial%%_*}))")"
    bvh="$archive/cmu-mocap/content/data/$subject/$trial.bvh"
    [[ -f "$bvh" ]] || { echo "cmu: no $bvh" >&2; exit 2; }
    [[ -f "$out" && "${RENTEARTH_CMU_FORCE:-0}" != 1 ]] && continue
    "$blender" -b --python-exit-code 1 -P "$here/cmu_to_mannequin.py" -- "$template" "$bvh" "$out" >> "$log" 2>&1 \
        || { tail -20 "$log" >&2; exit 1; }
    grep "cmu_to_mannequin: wrote $out" "$log"
done < "$list"

#!/usr/bin/env bash
# Bake the old rigged robot, crew aboard the starship, into the game: one .glb
# with its maps, under game/assets/robots/old_robot; see robot_to_glb.py.
#
#   apps/rentearth/bake/robot.sh [<folder>]
#
# <folder> is the download as it comes (rigged_robot.blend and "Robot
# textures/"), by default apps/rentearth/source/robots/old_robot, which is
# kept out of git; CREDITS.md beside the .glb says where it is from.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
store="${1:-$root/apps/rentearth/source/robots/old_robot}"
blender="${BLENDER:-$(command -v blender || echo /Applications/Blender.app/Contents/MacOS/Blender)}"
work="$root/target/rentearth-robot"
out="$root/apps/rentearth/game/assets/robots/old_robot"
[[ -f "$store/rigged_robot.blend" && -d "$store/Robot textures" && -x "$blender" ]] \
    || { echo "robot: need $store/rigged_robot.blend, its textures and Blender" >&2; exit 2; }
rm -rf "$work"
mkdir -p "$work" "$out"
cp "$store/rigged_robot.blend" "$work/robot.blend"
"$blender" -b --factory-startup "$work/robot.blend" --python-exit-code 1 -P "$here/robot_to_glb.py" -- \
    "$store/Robot textures" "$out/old_robot.glb" > "$work/blender.log" 2>&1 || { tail -30 "$work/blender.log" >&2; exit 1; }
grep "^robot_to_glb:" "$work/blender.log"

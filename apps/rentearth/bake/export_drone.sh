#!/usr/bin/env bash
# Export a companion drone from an Unreal project as FBX, then turn it into the
# game's glTF in Blender: one .glb with the gun on its arm, the laser and
# muzzle as nodes, and every sequence, under game/assets/drones/<name>.
#
#   apps/rentearth/bake/export_drone.sh [Aeris|Legacy]
#
# Same project and engine resolution as export_fbx.sh; Blender from PATH or
# BLENDER. The pack is Kozak Interactive's Advanced Companion Drone System,
# in the project under /Game/AdvancedCompanionDroneSystem.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
drone="${1:-Aeris}"
name="$(echo "$drone" | tr '[:upper:]' '[:lower:]')"
project="${RENTEARTH_UE_PROJECT:-$HOME/azure/DirectorCuts/DirectorCuts.uproject}"
[[ -d "$project" ]] && project="$(ls "$project"/*.uproject | head -1)"
ue="${UE_ROOT:-$HOME/Games/UE_5.9}"
editor="$ue/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
[[ -x "$editor" ]] || editor="$ue/Engine/Binaries/Linux/UnrealEditor"
blender="${BLENDER:-$(command -v blender || echo /Applications/Blender.app/Contents/MacOS/Blender)}"
[[ -f "$project" && -x "$editor" && -x "$blender" ]] || { echo "export_drone: need Unreal, a project and Blender" >&2; exit 2; }

fbx="$root/target/rentearth-drone/$name"
out="$root/apps/rentearth/game/assets/drones/$name"
rm -rf "$fbx"
mkdir -p "$fbx" "$out"

# Asset export needs no renderer, so the editor runs as a commandlet.
set +e
RENTEARTH_DRONE_OUT="$fbx" RENTEARTH_DRONE="$drone" perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-900}" \
    "$editor" "$project" -run=pythonscript -script="$here/export_drone.py" \
    -unattended -nosplash -nullrhi -abslog="$fbx/editor.log" > /dev/null 2>&1
set -e
grep -E "RENTEARTH_DRONE|Error: .*Python|Traceback" "$fbx/editor.log" | cut -c1-300 || true
grep -q "RENTEARTH_DRONE exit 0" "$fbx/editor.log" || { echo "export_drone: editor did not finish; see $fbx/editor.log" >&2; exit 1; }

# Half a metre across: 1K maps are already finer than the screen shows it.
RENTEARTH_TEXTURE_MAX="${RENTEARTH_TEXTURE_MAX:-1024}" \
    "$blender" -b --python-exit-code 1 -P "$here/drone_to_glb.py" -- "$fbx" "$out/$name.glb" \
    > "$fbx/blender.log" 2>&1 || { tail -20 "$fbx/blender.log" >&2; exit 1; }
grep "drone_to_glb" "$fbx/blender.log" || true
python3 -I "$here/four_weights.py" "$out/$name.glb"
python3 -I "$here/still_tracks.py" "$out/$name.glb"
ls -la "$out"

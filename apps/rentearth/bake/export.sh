#!/usr/bin/env bash
# Export a MetaHuman from an Unreal project as glTF, one file per sequence.
#
#   apps/rentearth/bake/export.sh [name]
#
# Same project and engine resolution as bake.sh. The glTF exporter ships with
# the engine but is off in most projects, so it is enabled for this run only
# rather than in the project's own .uproject.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
name="${1:-technician}"
project="${RENTEARTH_UE_PROJECT:-$HOME/azure/DirectorCuts/DirectorCuts.uproject}"
[[ -d "$project" ]] && project="$(ls "$project"/*.uproject | head -1)"
ue="${UE_ROOT:-$HOME/Games/UE_5.9}"
editor="$ue/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
[[ -x "$editor" ]] || editor="$ue/Engine/Binaries/Linux/UnrealEditor"
[[ -f "$project" && -x "$editor" ]] || { echo "export: need RENTEARTH_UE_PROJECT and UE_ROOT ($project, $editor)" >&2; exit 2; }

out="$root/apps/rentearth/game/assets/models/$name"
mkdir -p "$out" "$root/target/rentearth-export"
log="$root/target/rentearth-export/$name.log"

set +e
RENTEARTH_EXPORT_OUT="$out" perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1200}" \
    "$editor" "$project" /Engine/Maps/Entry -EnablePlugins=GLTFExporter -ExecCmds="py $here/export_gltf.py" \
    -unattended -nosplash -nosound -norhithread -windowed -ResX=800 -ResY=600 -abslog="$log" > /dev/null 2>&1
set -e
grep -E "RENTEARTH_EXPORT|Error: .*Python|Traceback" "$log" | cut -c1-300 || true
grep -q "RENTEARTH_EXPORT exit 0" "$log" || { echo "export: editor did not finish; see $log" >&2; exit 1; }
# bevy reads four bone weights a vertex; Unreal wrote eight.
[[ -n "${RENTEARTH_EXPORT_RAW:-}" ]] || python3 -I "$here/four_weights.py" "$out"/*.glb
ls -la "$out"

#!/usr/bin/env bash
# Export an outfit's raw meshes and textures from Unreal into the source
# store, fitted to nobody; the bake fits them to a character.
#
#   apps/rentearth/bake/export_outfit.sh <name> <content folder>[,<folder>...]
#   apps/rentearth/bake/export_outfit.sh soldier_v1 /Game/Soldier_Outfit_v1,/Game/Helmet_Outfit_v1
#
# Same project and engine resolution as export_fbx.sh.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
name="${1:?name}"
folders="${2:?content folders}"
project="${RENTEARTH_UE_PROJECT:-$HOME/azure/DirectorCuts/DirectorCuts.uproject}"
[[ -d "$project" ]] && project="$(ls "$project"/*.uproject | head -1)"
ue="${UE_ROOT:-$HOME/Games/UE_5.9}"
editor="$ue/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
[[ -x "$editor" ]] || editor="$ue/Engine/Binaries/Linux/UnrealEditor"
[[ -f "$project" && -x "$editor" ]] || { echo "export_outfit: need Unreal and a project" >&2; exit 2; }

# Built beside the store and swapped in whole: a run that dies half way
# leaves the last good export where it was.
out="$root/apps/rentearth/source/outfits/$name"
work="$root/target/rentearth-outfit/$name"
rm -rf "$work"
mkdir -p "$work"

set +e
RENTEARTH_OUTFIT_OUT="$work" RENTEARTH_OUTFIT_FOLDERS="$folders" perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" /Engine/Maps/Entry -ExecCmds="py $here/export_outfit.py" \
    -unattended -nosplash -nosound -norhithread -windowed -ResX=800 -ResY=600 -abslog="$work/editor.log" > /dev/null 2>&1
set -e
grep -E "RENTEARTH_OUTFIT|Error: .*Python|Traceback" "$work/editor.log" | cut -c1-300 || true
grep -q "RENTEARTH_OUTFIT exit 0" "$work/editor.log" || { echo "export_outfit: editor did not finish; see $work/editor.log" >&2; exit 1; }

mv "$work/editor.log" "$root/target/rentearth-outfit/$name.editor.log"
rm -rf "$out"
mkdir -p "$(dirname "$out")"
mv "$work" "$out"
ls -la "$out"

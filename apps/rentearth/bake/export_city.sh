#!/usr/bin/env bash
# Export a city from an Unreal project for the game: its layout, every piece
# as glTF with materials baked, textures kept once, and the opaque pieces as
# meshlet meshes, under game/assets/city/<name>.
#
#   apps/rentearth/bake/export_city.sh [name]
#
# name defaults to mega_city, Laya Design's "Open World Science fiction City"
# under /Game/Mega_City. Same project and engine resolution as export_fbx.sh.
#
# Steps, each its own script:
#   city_layout.py    the level's placements, decals, lights, effects (commandlet)
#   scene_extract.py  everything in the level as entities, for scene.json (commandlet)
#   city_export.py    each piece and material variant as a .glb (editor: baking draws)
#   city_to_game.py   textures shrunk and kept once, masks that cut nothing made
#                     opaque, the layout turned into the game's frame
#   city_meshlets     the opaque pieces as .meshlet_mesh (cargo, --features meshlet-bake)
#   city_collision    collision.json: each piece's cheapest fitting collision (cargo)
#   mesh_decals.py    mesh decals the baker drops, rebuilt from their graphs
#   scene_to_game.py  scene.json: every entity in the game's frame, linked to its piece
#   material_extract.py  the pack's material graphs as data (commandlet)
#   surfaces_to_game.py  surfaces.json: what its materials do beyond the bake (glow,
#                     scanlines, sliding light, sway), by packs/<name>.json's rules
#
# RENTEARTH_CITY_LEVEL, RENTEARTH_CITY_ROOT pick another pack; RENTEARTH_CITY_ONLY
# exports a few meshes by name to try a change; RENTEARTH_CITY_ACTORS keeps only
# actors whose label starts with one of its prefixes; RENTEARTH_CITY_DEST is the
# assets folder it lands under (default city); RENTEARTH_CITY_LIVE puts the
# finished bake somewhere else whole, as the asset drive's bakes/rentearth.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
name="${1:-mega_city}"
project="${RENTEARTH_UE_PROJECT:-$HOME/azure/DirectorCuts/DirectorCuts.uproject}"
[[ -d "$project" ]] && project="$(ls "$project"/*.uproject | head -1)"
ue="${UE_ROOT:-$HOME/Games/UE_5.9}"
editor="$ue/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
[[ -x "$editor" ]] || editor="$ue/Engine/Binaries/Linux/UnrealEditor"
[[ -f "$project" && -x "$editor" ]] || { echo "export_city: need Unreal and a project" >&2; exit 2; }

work="$root/target/rentearth-city/$name"
# Built beside the bake and swapped in at the end, so the game keeps the
# city it has (and a failed bake leaves it be) until the new one is whole.
out="$work/out"
live="${RENTEARTH_CITY_LIVE:-$root/apps/rentearth/game/assets/${RENTEARTH_CITY_DEST:-city}/$name}"
rm -rf "$work"
mkdir -p "$work" "$out"
run() { perl -e 'alarm shift; exec @ARGV' "$@"; }

set +e
RENTEARTH_CITY_OUT="$work/raw.json" run "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" -run=pythonscript -script="$here/city_layout.py" \
    -unattended -nosplash -nullrhi -abslog="$work/layout.log" > /dev/null 2>&1
set -e
grep -E "RENTEARTH_CITY (layout|failed)" "$work/layout.log" | sed 's/.*RENTEARTH_CITY/layout:/' || true
grep -q "RENTEARTH_CITY exit 0" "$work/layout.log" || { echo "export_city: layout failed; see $work/layout.log" >&2; exit 1; }

set +e
RENTEARTH_CITY_RAW="$work/raw.json" RENTEARTH_CITY_GLTF="$work/gltf" run "${RENTEARTH_EXPORT_TIMEOUT:-5400}" \
    "$editor" "$project" /Engine/Maps/Entry -EnablePlugins=GLTFExporter -ExecCmds="py $here/city_export.py" \
    -unattended -nosplash -nosound -norhithread -windowed -ResX=800 -ResY=600 -abslog="$work/export.log" > /dev/null 2>&1
set -e
grep -E "RENTEARTH_CITY (pieces|failed|error)" "$work/export.log" | sed 's/.*RENTEARTH_CITY/export:/' || true
grep -q "RENTEARTH_CITY exit 0" "$work/export.log" || { echo "export_city: export failed; see $work/export.log" >&2; exit 1; }

set +e
RENTEARTH_SCENE_OUT="$work/raw_scene.json" run "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" -run=pythonscript -script="$here/scene_extract.py" \
    -unattended -nosplash -nullrhi -abslog="$work/scene.log" > /dev/null 2>&1
set -e
grep -E "RENTEARTH_SCENE (entities|failed)" "$work/scene.log" | sed 's/.*RENTEARTH_SCENE/scene:/' || true
grep -q "RENTEARTH_SCENE exit 0" "$work/scene.log" || { echo "export_city: scene extract failed; see $work/scene.log" >&2; exit 1; }

set +e
RENTEARTH_MATERIAL_OUT="$work/materials.json" run "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" -run=pythonscript -script="$here/material_extract.py" \
    -unattended -nosplash -nullrhi -abslog="$work/materials.log" > /dev/null 2>&1
set -e
grep -q "RENTEARTH_MATERIAL exit 0" "$work/materials.log" || { echo "export_city: material extract failed; see $work/materials.log" >&2; exit 1; }

python3 -I "$here/city_to_game.py" "$work" "$out" | grep -v "city_to_game: piece "
masks="$(python3 -I "$here/mesh_decals.py" needs "$work/materials.json" | paste -sd, -)"
if [[ -n "$masks" ]]; then
    set +e
    RENTEARTH_TEX_ROOT="${RENTEARTH_MATERIAL_ROOT:-${RENTEARTH_CITY_ROOT:-/Game/Mega_City}}" RENTEARTH_TEX_ONLY="$masks" \
        RENTEARTH_TEX_OUT="$work/source_textures" run "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
        "$editor" "$project" -run=pythonscript -script="$here/texture_export.py" \
        -unattended -nosplash -nullrhi -abslog="$work/textures.log" > /dev/null 2>&1
    set -e
    grep -q "RENTEARTH_TEX exit 0" "$work/textures.log" || { echo "export_city: decal masks failed; see $work/textures.log" >&2; exit 1; }
    python3 -I "$here/mesh_decals.py" apply "$work/materials.json" "$work/source_textures" "$out"
fi
python3 -I "$here/scene_to_game.py" "$work/raw_scene.json" "$out/scene.json"
rules="$here/packs/$name.json"
[[ -f "$rules" ]] && python3 -I "$here/surfaces_to_game.py" "$work/materials.json" "$rules" "$out"
(cd "$root" && cargo run -q -p rentearth --features meshlet-bake --bin city_meshlets -- "$out")
(cd "$root" && cargo run -q -p rentearth --bin city_collision -- "$out")
# CREDITS.md is written by hand, not by the bake: kept across the swap.
[[ -f "$live/CREDITS.md" ]] && cp "$live/CREDITS.md" "$out/"
rm -rf "$live"
mkdir -p "$(dirname "$live")"
mv "$out" "$live"
du -sh "$live"

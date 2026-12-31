#!/usr/bin/env bash
# Export the Spaceship Kit's landed ship (Laya Design, DirectorCuts
# Content/Spaceship_Kit) through export_city.sh, into game/assets/ships/<name>:
# the ship blueprint, its gateway and landing gear, without the level's
# terrain, foliage and mountains; then blueprints.json, how the kit's
# blueprints put their parts together (blueprint_extract.py), and the
# materials' graphs and effective parameters (materials.json, material_params.json),
# flight.json, how its pawn flies (ship_flight.py), and states.json, what its
# flying blueprint adds and its turrets' rig (ship_states*.py).
#
#   apps/rentearth/bake/export_ship.sh [name]
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
name="${1:-spaceship_kit}"
export RENTEARTH_CITY_LEVEL="${RENTEARTH_CITY_LEVEL:-/Game/Spaceship_Kit/Level/L_spaceship_Landed}"
export RENTEARTH_CITY_ROOT="${RENTEARTH_CITY_ROOT:-/Game/Spaceship_Kit/Meshes}"
export RENTEARTH_CITY_ACTORS="${RENTEARTH_CITY_ACTORS:-BP_ship,BP_gateway,BP_landing_gear}"
export RENTEARTH_MATERIAL_ROOT="${RENTEARTH_MATERIAL_ROOT:-/Game/Spaceship_Kit}"
export RENTEARTH_CITY_DEST=ships
"$here/export_city.sh" "$name"

project="${RENTEARTH_UE_PROJECT:-$HOME/azure/DirectorCuts/DirectorCuts.uproject}"
[[ -d "$project" ]] && project="$(ls "$project"/*.uproject | head -1)"
ue="${UE_ROOT:-$HOME/Games/UE_5.9}"
editor="$ue/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
[[ -x "$editor" ]] || editor="$ue/Engine/Binaries/Linux/UnrealEditor"
work="$root/target/rentearth-city/$name"
live="$root/apps/rentearth/game/assets/ships/$name"
set +e
RENTEARTH_BP_ROOT="$RENTEARTH_MATERIAL_ROOT" RENTEARTH_BP_OUT="$live/blueprints.json" \
    perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" -run=pythonscript -script="$here/blueprint_extract.py" \
    -unattended -nosplash -nullrhi -abslog="$work/blueprints.log" > /dev/null 2>&1
set -e
grep -q "RENTEARTH_BP exit 0" "$work/blueprints.log" || { echo "export_ship: blueprint extract failed; see $work/blueprints.log" >&2; exit 1; }
grep "RENTEARTH_BP blueprint" "$work/blueprints.log" | sed 's/.*RENTEARTH_BP/blueprints:/'
python3 -I "$here/ship_flight.py" "$live/blueprints.json" "${RENTEARTH_SHIP_PAWN:-/Game/Spaceship_Kit/Blueprint/BP_ship_pawn}" "$live/flight.json"
set +e
RENTEARTH_PARAMS_ROOT="$RENTEARTH_MATERIAL_ROOT" RENTEARTH_PARAMS_OUT="$live/material_params.json" \
    perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" -run=pythonscript -script="$here/material_params.py" \
    -unattended -nosplash -nullrhi -abslog="$work/params.log" > /dev/null 2>&1
set -e
grep -q "RENTEARTH_PARAMS exit 0" "$work/params.log" || { echo "export_ship: material params failed; see $work/params.log" >&2; exit 1; }
cp "$work/materials.json" "$live/materials.json"
# What the flying ship has that the landed one has not (its reactors' gas, lit
# reactors, the flames' colours) and the turrets' rig, into states.json.
set +e
RENTEARTH_STATES_MESHES="${RENTEARTH_STATES_MESHES:-/Game/Spaceship_Kit/Meshes/Ship_parts/SM_reactor_FX}" \
    RENTEARTH_STATES_TEXTURES="${RENTEARTH_STATES_TEXTURES:-/Game/Spaceship_Kit/Textures/T_reactor/T_Reactor_FX}" \
    RENTEARTH_STATES_OUT="$work/states" perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" /Engine/Maps/Entry -EnablePlugins=GLTFExporter -ExecCmds="py $here/ship_states.py" \
    -unattended -nosplash -nosound -norhithread -windowed -ResX=800 -ResY=600 -abslog="$work/states.log" > /dev/null 2>&1
set -e
grep -q "RENTEARTH_STATES exit 0" "$work/states.log" || { echo "export_ship: states export failed; see $work/states.log" >&2; exit 1; }
python3 -I "$here/ship_states_to_game.py" "$work" "$live" \
    "${RENTEARTH_SHIP_LANDED:-/Game/Spaceship_Kit/Blueprint/BP_ship_landed}" \
    "${RENTEARTH_SHIP_FLYING:-/Game/Spaceship_Kit/Blueprint/BP_ship_Flying}"
# Materials the glTF baker flattened (the interior walls), drawn from their own
# source maps instead.
needs="$(python3 -I "$here/flat_bakes.py" needs "$work" "$live/materials.json" | paste -sd, -)"
if [[ -n "$needs" ]]; then
    set +e
    RENTEARTH_TEX_ROOT="$RENTEARTH_MATERIAL_ROOT" RENTEARTH_TEX_ONLY="$needs" RENTEARTH_TEX_OUT="$work/flat_textures" \
        perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
        "$editor" "$project" -run=pythonscript -script="$here/texture_export.py" \
        -unattended -nosplash -nullrhi -abslog="$work/flat.log" > /dev/null 2>&1
    set -e
    grep -q "RENTEARTH_TEX exit 0" "$work/flat.log" || { echo "export_ship: flat textures failed; see $work/flat.log" >&2; exit 1; }
    python3 -I "$here/flat_bakes.py" apply "$work" "$live/materials.json" "$work/flat_textures" "$live"
fi
# The cockpit chairs' rails split off their seats, so a seat rides its rail.
python3 -I "$here/chair_rails.py" "$live"

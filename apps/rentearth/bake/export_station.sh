#!/usr/bin/env bash
# Export a space station (Laya Design's Modular Space Cantina, DirectorCuts
# Content/Space_cantina) through export_city.sh: the demo level's pieces,
# placements, materials and collision, then blueprints.json and
# material_params.json as export_ship.sh takes them, and kit.json: every mesh's
# bounds, pivot, sockets and slots, to lay the modules out anew
# (kit_extract.py). Lands in
# game/assets/stations/<name>, or wherever RENTEARTH_CITY_LIVE says: the asset
# drive's bakes/rentearth while the station is staged there.
#
#   apps/rentearth/bake/export_station.sh [name]
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
name="${1:-space_cantina}"
export RENTEARTH_CITY_LEVEL="${RENTEARTH_CITY_LEVEL:-/Game/Space_cantina/Level/L_space_cantina}"
export RENTEARTH_CITY_ROOT="${RENTEARTH_CITY_ROOT:-/Game/Space_cantina/Meshes}"
export RENTEARTH_MATERIAL_ROOT="${RENTEARTH_MATERIAL_ROOT:-/Game/Space_cantina}"
export RENTEARTH_CITY_DEST=stations
"$here/export_city.sh" "$name"

project="${RENTEARTH_UE_PROJECT:-$HOME/azure/DirectorCuts/DirectorCuts.uproject}"
[[ -d "$project" ]] && project="$(ls "$project"/*.uproject | head -1)"
ue="${UE_ROOT:-$HOME/Games/UE_5.9}"
editor="$ue/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
[[ -x "$editor" ]] || editor="$ue/Engine/Binaries/Linux/UnrealEditor"
work="$root/target/rentearth-city/$name"
live="${RENTEARTH_CITY_LIVE:-$root/apps/rentearth/game/assets/stations/$name}"
set +e
RENTEARTH_BP_ROOT="$RENTEARTH_MATERIAL_ROOT" RENTEARTH_BP_OUT="$live/blueprints.json" \
    perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" -run=pythonscript -script="$here/blueprint_extract.py" \
    -unattended -nosplash -nullrhi -abslog="$work/blueprints.log" > /dev/null 2>&1
set -e
grep -q "RENTEARTH_BP exit 0" "$work/blueprints.log" || { echo "export_station: blueprint extract failed; see $work/blueprints.log" >&2; exit 1; }
grep "RENTEARTH_BP blueprint" "$work/blueprints.log" | sed 's/.*RENTEARTH_BP/blueprints:/'
set +e
RENTEARTH_PARAMS_ROOT="$RENTEARTH_MATERIAL_ROOT" RENTEARTH_PARAMS_OUT="$live/material_params.json" \
    perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" -run=pythonscript -script="$here/material_params.py" \
    -unattended -nosplash -nullrhi -abslog="$work/params.log" > /dev/null 2>&1
set -e
grep -q "RENTEARTH_PARAMS exit 0" "$work/params.log" || { echo "export_station: material params failed; see $work/params.log" >&2; exit 1; }
cp "$work/materials.json" "$live/materials.json"
set +e
RENTEARTH_KIT_ROOT="$RENTEARTH_CITY_ROOT" RENTEARTH_KIT_OUT="$live/kit.json" \
    perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" -run=pythonscript -script="$here/kit_extract.py" \
    -unattended -nosplash -nullrhi -abslog="$work/kit.log" > /dev/null 2>&1
set -e
grep -q "RENTEARTH_KIT exit 0" "$work/kit.log" || { echo "export_station: kit extract failed; see $work/kit.log" >&2; exit 1; }
grep "RENTEARTH_KIT meshes" "$work/kit.log" | sed 's/.*RENTEARTH_KIT/kit:/'

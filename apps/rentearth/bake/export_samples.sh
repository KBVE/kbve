#!/usr/bin/env bash
# Export a set of samples.json (sequences of an Epic sample project) as FBX
# into source/animations/<set>/, keeping those already there.
#
#   apps/rentearth/bake/export_samples.sh <set> [--force]
#
# RENTEARTH_SAMPLES_ALL=1 with RENTEARTH_SAMPLES_OUT=<dir> exports every
# sequence in the set's project there instead, by package path.
# Projects under RENTEARTH_SAMPLES_PROJECTS (default ~/Documents/Unreal
# Projects); engine UE_ROOT (default ~/Games/UE_5.8, the samples' own).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
set_name="${1:?usage: export_samples.sh <set> [--force]}"
force=0
[[ "${2:-}" == "--force" ]] && force=1
projects="${RENTEARTH_SAMPLES_PROJECTS:-$HOME/Documents/Unreal Projects}"
project="$projects/$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]]["project"])' "$here/samples.json" "$set_name")"
ue="${UE_ROOT:-$HOME/Games/UE_5.8}"
editor="$ue/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
[[ -x "$editor" ]] || editor="$ue/Engine/Binaries/Linux/UnrealEditor"
[[ -f "$project" && -x "$editor" ]] || { echo "export_samples: need $project and $editor" >&2; exit 2; }

out="${RENTEARTH_SAMPLES_OUT:-$root/apps/rentearth/source/animations/$set_name}"
log="$root/target/rentearth-samples/$set_name.log"
mkdir -p "$out" "$(dirname "$log")"

set +e
RENTEARTH_SAMPLES_SET="$set_name" RENTEARTH_SAMPLES_OUT="$out" RENTEARTH_SAMPLES_FORCE="$force" \
    RENTEARTH_SAMPLES_ALL="${RENTEARTH_SAMPLES_ALL:-0}" \
    perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" -ExecCmds="py $here/export_samples.py" \
    -unattended -nosplash -nosound -norhithread -windowed -ResX=800 -ResY=600 -abslog="$log" > /dev/null 2>&1
set -e
grep -E "RENTEARTH_SAMPLES|Error: .*Python|Traceback" "$log" | cut -c1-300 || true
grep -q "RENTEARTH_SAMPLES exit 0" "$log" || { echo "export_samples: did not finish clean; see $log" >&2; exit 1; }

#!/usr/bin/env bash
# Build a MetaHuman for the game from a source character; see character.py.
#
#   apps/rentearth/bake/character.sh [spec.json]
#
# Same project and engine resolution as bake.sh. The build lands in the host
# project's content under a RentEarth name; the report says where.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
project="${RENTEARTH_UE_PROJECT:-$HOME/azure/DirectorCuts/DirectorCuts.uproject}"
[[ -d "$project" ]] && project="$(ls "$project"/*.uproject | head -1)"
ue="${UE_ROOT:-$HOME/Games/UE_5.9}"
editor="$ue/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
[[ -x "$editor" ]] || editor="$ue/Engine/Binaries/Linux/UnrealEditor"
[[ -f "$project" && -x "$editor" ]] || { echo "character: need RENTEARTH_UE_PROJECT and UE_ROOT" >&2; exit 2; }

out="$root/target/rentearth-character"
mkdir -p "$out"
spec="${1:-}"
[[ -z "$spec" || -f "$spec" ]] || { echo "character: no spec at $spec" >&2; exit 2; }
log="$out/build.log"

set +e
RENTEARTH_CHAR_SPEC="${spec:+$(cd "$(dirname "$spec")" && pwd)/$(basename "$spec")}" \
RENTEARTH_CHAR_REPORT="$out/report.json" perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_CHAR_TIMEOUT:-1800}" \
    "$editor" "$project" /Engine/Maps/Entry -ExecCmds="py $here/character.py" \
    -unattended -nosplash -nosound -norhithread -windowed -ResX=800 -ResY=600 -abslog="$log" > /dev/null 2>&1
set -e
grep -E "RENTEARTH_CHAR|Error: .*Python|Traceback" "$log" | cut -c1-300 || true
grep -q "RENTEARTH_CHAR exit 0" "$log" || { echo "character: editor did not finish; see $log" >&2; exit 1; }

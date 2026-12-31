#!/bin/sh
# Runs the museum's animation flows offscreen: 0 only if the run finished and no check failed.
#   sh apps/rentearth/game/flows.sh [name|all|chains|shelf[:a,b]|gate]   (RENTEARTH_PREVIEW=1 for the preview bake)
# all: the flows of play; chains: sequences crossed one into the next; shelf:
# every sequence in the file and its packs played alone; gate: all and chains
# on the committed bake, then on the preview bake where there is one.
# RENTEARTH_FLOWS_TIMEOUT=<seconds> a run may take (3600; the shelf 14400): a
# run steps a sixtieth of a second a frame, so a busy machine is only slower.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
mode="${1:-all}"

previewed() {
    ls "$here"/assets/preview/models/*/character.glb > /dev/null 2>&1
}

if [ "$mode" = gate ]; then
    failed=0
    for run in all chains; do
        RENTEARTH_PREVIEW=0 sh "$0" "$run" || failed=1
    done
    if previewed; then
        for run in all chains; do
            RENTEARTH_PREVIEW=1 sh "$0" "$run" || failed=1
        done
    else
        echo "flows: no preview bake under assets/preview; only the committed bake was run"
    fi
    exit "$failed"
fi

bake=committed
if [ "${RENTEARTH_PREVIEW:-0}" = 1 ]; then
    bake=preview
    previewed || { echo "flows: RENTEARTH_PREVIEW=1 and no preview bake under assets/preview" >&2; exit 1; }
fi
case "$mode" in
    shelf*) allowed="${RENTEARTH_FLOWS_TIMEOUT:-14400}" ;;
    *) allowed="${RENTEARTH_FLOWS_TIMEOUT:-3600}" ;;
esac

cd "$root"
cargo build -q -p rentearth --bin rentearth
log="$(mktemp "${TMPDIR:-/tmp}/rentearth-flows.XXXXXX")"
status=0
env -u RENTEARTH_FLOWS_TIMEOUT \
    RENTEARTH_MUSEUM=1 RENTEARTH_MUSEUM_FLOW="$mode" RENTEARTH_SAVE="${RENTEARTH_SAVE:-0}" \
    RENTEARTH_CITY="${RENTEARTH_CITY:-0}" RENTEARTH_STATION="${RENTEARTH_STATION:-0}" \
    RENTEARTH_CROWD="${RENTEARTH_CROWD:-0}" RENTEARTH_CITIZENS="${RENTEARTH_CITIZENS:-0}" \
    RENTEARTH_BEASTS="${RENTEARTH_BEASTS:-0}" \
    RENTEARTH_SHOT="${RENTEARTH_SHOT:-$log.png}" RENTEARTH_SHOT_AT=999999 RENTEARTH_CANVAS="${RENTEARTH_CANVAS:-640x360}" \
    perl -e 'alarm shift; exec @ARGV' "$allowed" "${CARGO_TARGET_DIR:-target}/debug/rentearth" > "$log" 2>&1 || status=$?
rm -f "$log.png"
grep -E '^museum (flow|shelf|chain)' "$log" | sed "s/^/$bake: /" || true
if ! grep -qE '^museum (flows|shelf|chains): [0-9]+ run' "$log"; then
    echo "flows: $mode on the $bake bake did not finish (exit $status, $allowed s allowed); see $log" >&2
    exit 1
fi
if [ "$status" -ne 0 ]; then
    echo "flows: $mode on the $bake bake failed; see $log" >&2
    exit 1
fi
rm -f "$log"

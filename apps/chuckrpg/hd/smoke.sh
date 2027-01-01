#!/bin/sh
# Two headless Godot players in a zone of their own. GODOT is the 4.8 editor's binary.
set -eu
cd "$(dirname "$0")/../../.."
GODOT=${GODOT:-godot}
command -v "$GODOT" >/dev/null || { echo "smoke: set GODOT to the Godot 4.8 binary" >&2; exit 1; }
case $("$GODOT" --version) in
4.8.*) ;;
*) echo "smoke: $GODOT is not Godot 4.8" >&2; exit 1 ;;
esac
PORT=${PORT:-7291}
LOG=$(mktemp)
cargo build -p chuckrpg-hd -p psx-zone
env -u SUPABASE_URL -u SAVES_DB ZONE_ADDR="127.0.0.1:$PORT" dist/target/debug/psx-zone &
ZONE=$!
# One with accounts, which nobody here signs in to.
CLOSED=$((PORT + 1))
env -u SAVES_DB SUPABASE_URL=http://127.0.0.1:9 ZONE_ADDR="127.0.0.1:$CLOSED" dist/target/debug/psx-zone &
GUARDED=$!
trap 'kill $ZONE $GUARDED 2>/dev/null; rm -f "$LOG"' EXIT
for at in "$ZONE $PORT" "$GUARDED $CLOSED"; do
	until curl -fs "http://127.0.0.1:${at#* }/health" >/dev/null; do
		kill -0 "${at% *}" || exit 1
		sleep 0.2
	done
done
# Listed before the import: Godot 4.8 aborts when it quits soon after an import has found an extension.
sh apps/chuckrpg/hd/models.sh
mkdir -p apps/chuckrpg/hd/godot/.godot
echo res://chuckrpg_hd.gdextension >apps/chuckrpg/hd/godot/.godot/extension_list.cfg
"$GODOT" --headless --path apps/chuckrpg/hd/godot --import >"$LOG" 2>&1 || { cat "$LOG"; exit 1; }
"$GODOT" --headless --path apps/chuckrpg/hd/godot --script res://tests/smoke.gd -- "ws://127.0.0.1:$PORT/ws" 2>&1 | tee "$LOG"
"$GODOT" --headless --path apps/chuckrpg/hd/godot --quit-after 200 -- "--zone=ws://127.0.0.1:$PORT/ws" >>"$LOG" 2>&1
"$GODOT" --headless --path apps/chuckrpg/hd/godot --script res://tests/refused.gd -- "ws://127.0.0.1:$CLOSED/ws" 2>&1 | tee -a "$LOG"
"$GODOT" --headless --path apps/chuckrpg/hd/godot --script res://tests/bodies.gd 2>&1 | tee -a "$LOG"
grep -q '^REFUSED$' "$LOG" || exit 1
grep -q '^BODIES$' "$LOG" || { [ -z "${CI:-}" ] && grep -q '^NO MODELS$' "$LOG"; } || exit 1
# A script that does not parse leaves Godot's own exit code at 0.
grep -q '^PASSED$' "$LOG" || exit 1
if grep -A4 'SCRIPT ERROR\|SHADER ERROR\|panicked' "$LOG"; then exit 1; fi

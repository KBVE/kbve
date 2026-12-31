#!/bin/sh
# Every test, in Godot with no window. GODOT is the 4.8 editor's binary.
set -eu
cd "$(dirname "$0")"
GODOT=${GODOT:-godot}
command -v "$GODOT" >/dev/null || { echo "test: set GODOT to the Godot 4.8 binary" >&2; exit 1; }
case $("$GODOT" --version) in
4.8.*) ;;
*) echo "test: $GODOT is not Godot 4.8" >&2; exit 1 ;;
esac
LOG=$(mktemp)
trap 'rm -f "$LOG"' EXIT
"$GODOT" --headless --path . --import >"$LOG" 2>&1 || { cat "$LOG"; exit 1; }
# --quit-after, as a script that fails before its quit() would run for ever.
"$GODOT" --headless --path . --quit-after 600 --script res://tests/run.gd 2>&1 | tee "$LOG"
# A script that does not parse leaves Godot's own exit code at 0.
grep -q '^PASSED: ' "$LOG" || exit 1
if grep 'SCRIPT ERROR' "$LOG"; then exit 1; fi

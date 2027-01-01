#!/bin/sh
# The game without a window: two players and a duel in a quiet town, and at the
# same time one player among the horde, each in a town of its own.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
GODOT=$(sh "$root/godot/find.sh")
PORT=${PORT:-7385}
logs=$(mktemp -d)
pids=
trap 'kill $pids 2>/dev/null || true; rm -rf "$logs"' EXIT

(cd "$root" && cargo build -p opsz-server -p opsz-bridge)
sh "$here/import.sh" >"$logs/import" 2>&1 || { cat "$logs/import"; exit 1; }

serve() {
	env -u SUPABASE_JWT_SECRET OPSZ_ADDR="127.0.0.1:$1" OPSZ_ZOMBIES="$2" \
		"$root/dist/target/debug/opsz-server" >"$logs/server-$1" 2>&1 &
	pids="$pids $!"
	tries=0
	until curl -fs "http://127.0.0.1:$1/healthz" >/dev/null; do
		tries=$((tries + 1))
		kill -0 $! 2>/dev/null && [ $tries -lt 50 ] || { cat "$logs/server-$1"; exit 1; }
		sleep 0.2
	done
}
serve "$PORT" 0
serve "$((PORT + 1))" 50

"$GODOT" --headless --path "$here/game" --script res://tests/smoke.gd -- "ws://127.0.0.1:$PORT/ws" >"$logs/duel" 2>&1 &
duel=$!
"$GODOT" --headless --path "$here/game" --script res://tests/horde.gd -- "--server=ws://127.0.0.1:$((PORT + 1))/ws" >"$logs/horde" 2>&1 &
horde=$!
pids="$pids $duel $horde"
wait "$duel" || true
wait "$horde" || true

bad=0
for log in duel horde; do
	echo "== $log"
	cat "$logs/$log"
	# A script that does not parse leaves Godot's own exit code at 0.
	grep -q '^PASSED$' "$logs/$log" || bad=1
	! grep -q 'SCRIPT ERROR\|SHADER ERROR\|panicked\|opsz:' "$logs/$log" || bad=1
done
for log in "$logs"/server-*; do
	! grep -A4 'panicked' "$log" || bad=1
done
exit $bad

#!/bin/sh
# usage: smoke.sh IMAGE [command...]
# It answers, and lets nobody in without a token. A command then runs against it,
# with EDGE_HOST and EDGE_PORT set. The settings are dummies; nothing real is reached.
set -eu
image=$1
shift
id=$(docker run -d -p 127.0.0.1::9000 \
    -e JWT_SECRET=super-secret-jwt-token-with-at-least-32-characters-long -e VERIFY_JWT=true \
    -e SUPABASE_URL=http://localhost:54321 -e SUPABASE_ANON_KEY=dummy-anon-key \
    -e SUPABASE_SERVICE_ROLE_KEY=dummy-service-role-key \
    -e CLICKHOUSE_ENDPOINT=http://localhost:8123 -e CLICKHOUSE_USER=default -e CLICKHOUSE_PASSWORD=dummy \
    "$image" start --main-service /home/deno/functions/main -p 9000)
trap 'docker rm -f "$id" >/dev/null' EXIT
port=$(docker port "$id" 9000 | head -1 | sed 's/.*://')
status() { curl -s -o /dev/null -m 10 -w '%{http_code}' "http://127.0.0.1:$port/$1" || true; }

for _ in $(seq 1 30); do
    [ "$(status health)" = 200 ] && break
    sleep 1
done
health=$(status health)
vault=$(status vault-reader)
echo "health $health, vault-reader without a token $vault"
[ "$health" = 200 ] && [ "$vault" = 401 ] || { docker logs "$id"; exit 1; }
[ $# -eq 0 ] || EDGE_HOST=127.0.0.1 EDGE_PORT=$port "$@"

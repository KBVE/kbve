#!/bin/sh
# usage: smoke.sh IMAGE
# It answers with nothing behind it, and no desktop opens without a session.
set -eu
id=$(docker run -d -p 127.0.0.1::8080 -e SUPABASE_URL=http://127.0.0.1:9 -e SUPABASE_ANON_KEY=smoke \
    -e KASM_UPSTREAM_URL=https://127.0.0.1:9 -e KASM_NAV_URL=http://127.0.0.1:9/open \
    -e GUACAMOLE_UPSTREAM_URL=http://127.0.0.1:9 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 8080 | head -1)"
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || { docker logs "$id"; exit 1; }
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/dashboard/kasm/workspaces")" = 401 ] || { docker logs "$id"; exit 1; }
echo "health ok, no session is refused"

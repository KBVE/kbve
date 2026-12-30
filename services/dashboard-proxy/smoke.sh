#!/bin/sh
# usage: smoke.sh IMAGE
# It answers with nothing behind it, and no dashboard opens without a session.
set -eu
id=$(docker run -d -p 127.0.0.1::8080 -e SUPABASE_URL=http://127.0.0.1:9 -e SUPABASE_ANON_KEY=smoke \
    -e VIBESHINE_UPSTREAM_URL=https://127.0.0.1:9 -e VIBESHINE_MACHINE=smoke "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 8080 | head -1)"
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || { docker logs "$id"; exit 1; }
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/dashboard/grafana/proxy/x")" = 401 ] || { docker logs "$id"; exit 1; }
echo "health ok, no session is refused"

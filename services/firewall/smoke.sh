#!/bin/sh
# usage: smoke.sh IMAGE
# It answers with no database behind it, and is not ready.
set -eu
id=$(docker run -d -p 127.0.0.1::8080 -e KBVE_PG_RW_URL=postgres://smoke:smoke@127.0.0.1:9/smoke "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 8080 | head -1)"
curl -fsS --retry 60 --retry-delay 1 --retry-all-errors "$at/health" | grep -q '"ready":false' || { docker logs "$id"; exit 1; }
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/ready")" = 503 ] || { docker logs "$id"; exit 1; }
echo "health ok, not ready without a database"

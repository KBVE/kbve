#!/bin/sh
# usage: smoke.sh IMAGE
# It serves the site inside the binary, and is not ready without a database.
set -eu
id=$(docker run -d -p 127.0.0.1::5400 -e WALLET_URL=http://127.0.0.1:9 -e KBVE_PG_RW_URL=postgres://x:x@127.0.0.1:9/x "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 5400 | head -1)"
fail() { echo "$1"; docker logs "$id"; exit 1; }
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || fail "no health"
curl -fsS "$at/" | grep -q '<title>KBVE Jobs' || fail "no front page"
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/ready")" = 503 ] || fail "ready without a database"
echo "health ok, site served, not ready without a database"

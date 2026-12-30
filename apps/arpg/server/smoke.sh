#!/bin/sh
# usage: smoke.sh IMAGE
# It runs its world with no database, no cache and no Agones beside it.
set -eu
id=$(docker run -d -p 127.0.0.1::7979 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 7979 | head -1)"
fail() { echo "$1"; docker logs "$id"; exit 1; }
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/healthz" || fail "no health"
docker logs "$id" 2>&1 | grep -q 'itemdb loaded into sim' || fail "no items"
echo "health ok, items loaded"

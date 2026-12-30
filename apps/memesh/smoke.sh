#!/bin/sh
# usage: smoke.sh IMAGE
# It serves the built site, and its API says so when nothing is behind it.
set -eu
id=$(docker run -d -p 127.0.0.1::4321 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 4321 | head -1)"
fail() { echo "$1"; docker logs "$id"; exit 1; }
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || fail "no health"
curl -fsS "$at/" | grep -q '<title>Meme.sh' || fail "no front page"
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/api/v1/feed")" = 503 ] || fail "the API should be off"
echo "health ok, site served"

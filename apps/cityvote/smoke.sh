#!/bin/sh
# usage: smoke.sh IMAGE
set -eu
id=$(docker run -d -p 127.0.0.1::4321 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 4321 | head -1)"
fail() { echo "$1"; docker logs "$id"; exit 1; }
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || fail "no health"
curl -fsS "$at/" | grep -qi '<title>[^<]*CityVote' || fail "no front page"
echo "health ok, site served"

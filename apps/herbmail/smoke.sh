#!/bin/sh
# usage: smoke.sh IMAGE
# It serves the built site.
set -eu
id=$(docker run -d -p 127.0.0.1::8080 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 8080 | head -1)"
fail() { echo "$1"; docker logs "$id"; exit 1; }
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || fail "no health"
curl -fsS "$at/" | grep -q '<title>Herbmail' || fail "no front page"
curl -fsS "$at/login/" | grep -q '<title>Sign in' || fail "no sign-in page"
echo "health ok, site served"

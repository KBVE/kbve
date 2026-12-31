#!/bin/sh
# usage: smoke.sh IMAGE
# It serves the site, and the module each of the two browser builds names.
set -eu
id=$(docker run -d -p 127.0.0.1::4323 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 4323 | head -1)"
fail() { echo "$1"; docker logs "$id"; exit 1; }
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || fail "no health"
curl -fsS "$at/" | grep -qi '<title>[^<]*RareIcon' || fail "no front page"
curl -fsSI "$at/play/" | grep -qi '^cross-origin-opener-policy: same-origin' || fail "/play is not isolated"
for build in build build-gl2; do
    wasm=$(curl -fsS "$at/play/$build/build.json" | sed -n 's/.*"wasm": "\(.*\)".*/\1/p')
    [ -n "$wasm" ] || fail "$build names no module"
    curl -fsS "$at/play/$build/$wasm" | head -c 4 | grep -aq '^.asm' || fail "$build has no module"
done
echo "health ok, site and both game builds served"

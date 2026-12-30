#!/bin/sh
# usage: smoke.sh IMAGE
# It answers, its definitions are in the image, and nothing runs without sign-in.
set -eu
id=$(docker run -d -p 127.0.0.1::8080 -e NO_COLOR=1 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 8080 | head -1)"
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || { docker logs "$id"; exit 1; }
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/api/workflows")" = 503 ] || { docker logs "$id"; exit 1; }
docker logs "$id" 2>&1 | grep -q 'definitions loaded count=[1-9]' || { docker logs "$id"; exit 1; }
echo "health ok, definitions loaded, closed without sign-in"

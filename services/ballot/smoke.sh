#!/bin/sh
# usage: smoke.sh IMAGE
# It answers, and a request without a session is refused.
set -eu
id=$(docker run -d -p 127.0.0.1::8080 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 8080 | head -1)"
curl -fsS --retry 30 --retry-delay 1 --retry-all-errors "$at/health" | grep -q '"status":"ok"' || { docker logs "$id"; exit 1; }
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/api/v1/ballot/me")" = 401 ] || { docker logs "$id"; exit 1; }
echo "health ok, no session is refused"

#!/bin/sh
# usage: smoke.sh IMAGE
# With no token it stays off Discord and still answers its probes.
set -eu
id=$(docker run -d -p 127.0.0.1::4322 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 4322 | head -1)"
curl -fsS --retry 30 --retry-delay 1 --retry-all-errors "$at/health" | grep -q '"status":"ok"' || { docker logs "$id"; exit 1; }
curl -fsS -o /dev/null "$at/healthz" || { docker logs "$id"; exit 1; }
echo "health ok without a token"

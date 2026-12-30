#!/bin/sh
# usage: smoke.sh IMAGE
# It answers without a cluster, and says so instead of inventing a server.
set -eu
id=$(docker run -d -p 127.0.0.1::9002 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 9002 | head -1)"
curl -fsS --retry 30 --retry-delay 1 --retry-all-errors "$at/health" | grep -q '"service":"factorio-ctl"' || { docker logs "$id"; exit 1; }
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/factorio/server")" = 503 ] || { docker logs "$id"; exit 1; }
echo "health ok, no cluster is a 503"

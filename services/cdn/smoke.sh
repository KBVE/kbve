#!/bin/sh
# usage: smoke.sh IMAGE
# It answers, serves the shared assets, and a bundle it cannot fetch is never cached.
set -eu
id=$(docker run -d -p 127.0.0.1::8080 --tmpfs /data:uid=10001 -e CDN_ORIGIN=http://127.0.0.1:9 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
port=$(docker port "$id" 8080 | head -1 | sed 's/.*://')
at="http://127.0.0.1:$port"
for _ in $(seq 1 30); do
    [ "$(curl -s -m 5 "$at/health")" = ok ] && break
    sleep 1
done
asset=$(cd "$(dirname "$0")/assets" && find . -type f ! -name '.*' | sort | head -1 | cut -c3-)
curl -fsS -o /dev/null "$at/assets/$asset" || { docker logs "$id"; exit 1; }
curl -s -D - -o /dev/null -m 15 "$at/_kbve/missing.js" | grep -qi '^cache-control: no-store'
echo "health ok, served $asset, a missing bundle is not cached"

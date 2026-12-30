#!/bin/sh
# usage: smoke.sh IMAGE
# It answers with no VPN and no tracker list, ffmpeg is there, and its API wants the token.
set -eu
id=$(docker run -d -p 127.0.0.1::8080 -e REEL_API_TOKEN=smoke -e REEL_TRACKERS_URLS=off "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 8080 | head -1)"
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/healthz" || { docker logs "$id"; exit 1; }
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/torrents")" = 401 ] || { docker logs "$id"; exit 1; }
curl -fsS -o /dev/null -H 'Authorization: Bearer smoke' "$at/torrents" || { docker logs "$id"; exit 1; }
docker exec "$id" ffprobe -version >/dev/null
echo "health ok, no token is refused"

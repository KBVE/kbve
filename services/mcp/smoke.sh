#!/bin/sh
# usage: smoke.sh IMAGE
# It names a missing setting instead of starting, and starts once it has them all.
set -eu

if out=$(docker run --rm "$1" 2>&1); then echo "it started without its settings" >&2; exit 1; fi
echo "$out" | grep -q 'MAIL_URL is not set'

name="mcp-smoke-$$"
trap 'docker rm -f "$name" >/dev/null 2>&1' EXIT
docker run -d --name "$name" -p 127.0.0.1::5700 \
    -e MAIL_URL=http://x -e DASHBOARD_URL=http://x -e METRICS_URL=http://x "$1" >/dev/null
url="http://$(docker port "$name" 5700/tcp | head -1)"
for _ in $(seq 1 30); do curl -fs "$url/health" >/dev/null && exit 0; sleep 1; done
docker logs "$name"
exit 1

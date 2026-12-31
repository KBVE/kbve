#!/bin/sh
set -eu

image=$1
container=$(docker run -d --rm -e BBS_ENABLED=false -p 127.0.0.1::8080 "$image")
trap 'docker rm -f "$container" >/dev/null 2>&1 || true' EXIT

port=$(docker port "$container" 8080/tcp | awk -F: 'END { print $NF }')
attempt=0
while [ "$attempt" -lt 30 ]; do
    if curl -fsS "http://127.0.0.1:$port/health" >/dev/null 2>&1; then
        exit 0
    fi
    attempt=$((attempt + 1))
    sleep 1
done

docker logs "$container"
exit 1

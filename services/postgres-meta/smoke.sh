#!/bin/sh
# usage: smoke.sh IMAGE. It starts without a database, answers, and is not root.
set -eu
id=$(docker run -d "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
[ "$(docker exec "$id" id -un)" = node ]
for _ in $(seq 1 30); do
    if docker exec "$id" node -e 'fetch("http://127.0.0.1:8080/health").then((r) => process.exit(r.ok ? 0 : 1), () => process.exit(1))'; then
        echo "healthy"
        exit 0
    fi
    sleep 1
done
docker logs "$id"
exit 1

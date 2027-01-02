#!/bin/sh
# usage: smoke.sh IMAGE
# The builder runs, moon reads a workspace, and the server serves what a build left.
set -eu

docker run --rm --entrypoint kbve-graph "$1" --help >/dev/null
docker run --rm --entrypoint sh "$1" -c 'mkdir -p /tmp/r/.moon && cd /tmp/r &&
    echo "projects: []" > .moon/workspace.yml &&
    python -c "from pathlib import Path; from kbve_graph.projects import query_moon; query_moon(Path(\".\"))" &&
    moon query projects' | grep -q '"projects"'

name="graph-smoke-$$"
trap 'docker rm -f "$name" >/dev/null 2>&1' EXIT
docker run -d --name "$name" -p 127.0.0.1::8080 -e GRAPH_DATA=/tmp/data --entrypoint sh "$1" -c \
    'mkdir -p /tmp/data/current && echo "{}" > /tmp/data/current/report.json && exec /app/graph-web' >/dev/null
url="http://$(docker port "$name" 8080/tcp | head -1)"
for _ in $(seq 1 30); do curl -fs "$url/healthz" >/dev/null && break; sleep 1; done
[ "$(curl -fsS "$url/graphify/report.json")" = '{}' ]

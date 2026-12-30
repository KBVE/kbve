#!/bin/sh
# usage: smoke.sh IMAGE [command...]
# The tools start, and not as root. A command then runs with the image up as kubectl-e2e.
set -eu
image=$1
shift
docker run --rm --entrypoint sh "$image" -c '
    set -e
    [ "$(id -u)" = 10001 ]
    kbve-kubectl --help >/dev/null
    kubectl version --client
    cmctl version --client >/dev/null
    for tool in bash curl jq openssl; do command -v "$tool" >/dev/null; done'
[ $# -eq 0 ] && exit 0
docker run -d --name kubectl-e2e --entrypoint sleep "$image" infinity >/dev/null
trap 'docker rm -f kubectl-e2e >/dev/null' EXIT
"$@"

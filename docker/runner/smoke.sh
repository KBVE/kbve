#!/bin/sh
# usage: smoke.sh IMAGE. What a job needs is there, and the ways to root are not.
set -eu
docker run --rm --entrypoint sh "$1" -euc '
    [ "$(id -u)" = 1001 ] || { echo "runs as $(id -u)"; exit 1; }
    ! command -v sudo || { echo "sudo is there"; exit 1; }
    ! id -nG | grep -qwE "sudo|docker" || { echo "groups: $(id -nG)"; exit 1; }
    git --version
    jq --version
    buildctl --version
    ./bin/Runner.Listener --version
'

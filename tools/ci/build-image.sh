#!/bin/sh
# usage: build-image.sh FOLDER CONTEXT TAG. Builds FOLDER/Dockerfile and runs its smoke.sh.
set -eu
docker build -f "$1/Dockerfile" -t "$3" "$2"
if [ -f "$1/smoke.sh" ]; then
    sh "$1/smoke.sh" "$3"
else
    echo "$1 has no smoke.sh, so nothing ran the image"
fi

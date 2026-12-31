#!/bin/sh
# usage: smoke.sh IMAGE
# The plugins built here are in the image. It does not start the server, which
# downloads the game first.
set -eu
docker run --rm --platform linux/amd64 --entrypoint sh "$1" -c '
for f in /plugins/kbve-velocity-commands.jar /plugins/kbve-mc-relay.jar; do
    [ -s "$f" ] || { echo "missing: $f"; exit 1; }
done'
echo "the plugins are in place"

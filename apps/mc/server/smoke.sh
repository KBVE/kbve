#!/bin/sh
# usage: smoke.sh IMAGE
# The plugins built here are in the image. It does not start the server, which
# downloads the game first.
set -eu
docker run --rm --platform linux/amd64 --entrypoint sh "$1" -c '
for f in /mods/behavior_statetree*.jar /mods/mc_auth*.jar /mods/kbve-mc-uplink-*.jar /usr/local/share/server-icon.png; do
    [ -s "$f" ] || { echo "missing: $f"; exit 1; }
done'
echo "the plugins are in place"

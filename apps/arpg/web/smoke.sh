#!/bin/sh
# usage: smoke.sh IMAGE
# It serves the client, and the art is a picture and not an LFS pointer.
set -eu
id=$(docker run -d -p 127.0.0.1::5402 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 5402 | head -1)"
fail() { echo "$1"; docker logs "$id"; exit 1; }
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/" || fail "no client"
curl -fsS -o /dev/null "$at/arpg-embed.js" || fail "no embed bundle"
curl -fsS "$at/assets/arcade/arpg/environment/structures/shrine/shrine.png" | head -c 8 | grep -aq PNG || fail "the art is not a picture"
echo "client, embed and art served"

#!/bin/sh
# usage: smoke.sh IMAGE. The image holds one ext4 root filesystem with an init in it.
set -eu
tmp=$(mktemp -d)
id=$(docker create "$1")
trap 'docker rm -f "$id" >/dev/null; rm -rf "$tmp"' EXIT
docker cp "$id:/rootfs.ext4" "$tmp/rootfs.ext4"
debugfs -R 'stat /init' "$tmp/rootfs.ext4" 2>/dev/null | grep -q 'Type: regular' || { echo "no init"; exit 1; }
echo "rootfs ok"

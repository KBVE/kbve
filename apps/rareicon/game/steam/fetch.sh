#!/usr/bin/env bash
set -euo pipefail

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../../.." && pwd)
run=${1:-}
[[ "$run" =~ ^[0-9]+$ ]] || { echo "fetch.sh: usage: fetch.sh <run id of rareicon-steam.yml>" >&2; exit 1; }
command -v gh >/dev/null 2>&1 || { echo "fetch.sh: needs gh" >&2; exit 1; }

cd "$root"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
gh run download "$run" --pattern 'rareicon-*' --dir "$tmp"
mkdir -p dist/steam
for p in linux windows macos; do
    rm -rf "dist/steam/$p"
    tar -C dist/steam -xzf "$tmp/rareicon-$p/$p.tar.gz"
done
ls -lh dist/steam/linux dist/steam/windows dist/steam/macos

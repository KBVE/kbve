#!/bin/sh
set -eu

cd "$(dirname "$0")"
[ "${1:-}" = check ] || { echo 'usage: models.sh check' >&2; exit 1; }

find public/models public/textures \( -name '*.glb' -o -name '*.png' \) -type f | while IFS= read -r model; do
    if head -c 64 "$model" | grep -q '^version https://git-lfs.github.com/spec/v1$'; then
        echo "models.sh: $model is an LFS pointer; run ./kbve.sh -lfs chuckrpg pull" >&2
        exit 1
    fi
done

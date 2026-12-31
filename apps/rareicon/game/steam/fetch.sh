#!/usr/bin/env bash
# Downloads CI's Linux and Windows depots into dist/steam/, so the Mac can
# upload all three platforms as one build.
#
# Usage: bash apps/rareicon/game/steam/fetch.sh [ref]
#
# `ref` defaults to main: the newest pipeline there in which both dist jobs
# passed. Needs `glab`, logged in to the project.
set -euo pipefail

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../../.." && pwd)
ref=${1:-main}

command -v glab >/dev/null 2>&1 || { echo "fetch.sh: needs glab" >&2; exit 1; }

cd "$root"
for p in linux windows; do
    rm -rf "dist/steam/$p"
    glab job artifact "$ref" "rareicon-game-dist-$p"
    [ -d "dist/steam/$p" ] || { echo "fetch.sh: rareicon-game-dist-$p on $ref left no dist/steam/$p" >&2; exit 1; }
done
# A zip does not always keep the bit, and Steam installs what the depot holds.
chmod +x dist/steam/linux/rareicon
ls -lh dist/steam/linux dist/steam/windows

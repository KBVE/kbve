#!/usr/bin/env bash
set -euo pipefail

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../../.." && pwd)
cd "$root"
sh tools/lfs/pull.sh rareicon
sh tools/assert-spritepack.sh apps/rareicon/game/published/assets.pak
cp apps/rareicon/game/published/assets.pak apps/rareicon/game/assets.pak

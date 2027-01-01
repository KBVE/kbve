#!/usr/bin/env bash
# Asserts the .gitattributes LFS rules survive a product-directory rename.
#
# The repo moves each product into its own directory named after the product
# -- apps/herbmail/game becomes apps/herbmail/game-herbmail -- while the
# LFS rules name those directories. A rule pinned to the old name matches
# nothing after the move and the next .glb commits as a plain git blob, so
# the paths below are checked against the names they will have, not the ones
# they have now.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

fails=0

expect() {
	local want="$1" path="$2"
	local got
	got=$(git check-attr filter -- "$path" | sed 's/.*: //')
	if [ "$got" != "$want" ]; then
		echo "FAIL  $path: filter=$got, wanted $want"
		fails=$((fails + 1))
	fi
}

expect lfs apps/arpg/web/public/assets/arcade/arpg/sprites/hero.png
expect lfs apps/arpg/web-arpg/public/assets/arcade/arpg/sprites/hero.png
expect lfs apps/rareicon/game/sheets/adventurer/characters.png
expect lfs apps/rentearth/game/assets/creatures/armor.png
expect lfs apps/rentearth/game/assets/creatures/armor.webp
expect lfs apps/rentearth/game/assets/creatures/armor.bin
expect lfs apps/rentearth/source/metahuman/example/ExportManifest.json
expect lfs apps/chuckrpg/game/public/models/horse.glb
expect lfs apps/kbve/desktop/src-tauri/resources/start.wav

expect unspecified unreal/KBVEROWS/Source/ThirdParty/lib/libkbve.a
expect unspecified docs/itemdb/art/item.aseprite
expect unspecified apps/rentearth/web/public/screenshot.jpg
expect unspecified apps/arpg/web-arpg/package.json

python3 tools/guards/check-lfs-coverage.py >/dev/null || {
	echo "FAIL  guard is not green on the current tree"
	fails=$((fails + 1))
}

if [ "$fails" -ne 0 ]; then
	echo "$fails assertion(s) failed"
	exit 1
fi
echo "lfs coverage rules OK"

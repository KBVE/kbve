#!/bin/sh
# Writes <path>.png under $pictures from every docs/itemdb/art/<path>.aseprite, and
# from those the picture of every item whose row is a `variant`. A <path>.pack.aseprite
# is the same item in the shape of its grid, 32 dots to a cell. Needs Aseprite.
set -eu
cd "$(dirname -- "$0")/../.."
art=docs/itemdb/art
# Where the rows' `img` paths are served from.
pictures=apps/kbve/web/public/assets/items
# Not in this repo yet: with no sources there is nothing to export.
[ -d "$art" ] || { echo "item-art: $art is not in this checkout, so there is nothing to export" >&2; exit 0; }
command -v aseprite >/dev/null || { echo "item-art: aseprite is not on PATH" >&2; exit 1; }
find "$art" -name '*.aseprite' | LC_ALL=C sort | while read -r from; do
	path=${from#"$art"/}
	to="$pictures/${path%.aseprite}.png"
	size=$(aseprite -b "$from" --format json-array --data /dev/stdout --sheet /dev/null 2>/dev/null | sed -n 's/.*"sourceSize": { "w": \([0-9]*\), "h": \([0-9]*\) }.*/\1x\2/p' | head -1)
	case $path:$size in
	*.pack.aseprite:32x64 | *.pack.aseprite:64x32 | *.pack.aseprite:32x96 | *.pack.aseprite:96x32) ;;
	*.pack.aseprite:*) echo "item-art: $from is ${size:-unreadable}, not one cell by two or three of 32" >&2; exit 1 ;;
	*:64x64) ;;
	*) echo "item-art: $from is ${size:-unreadable}, not 64x64" >&2; exit 1 ;;
	esac
	mkdir -p "$(dirname "$to")"
	aseprite -b "$from" --color-mode rgb --save-as "$to"
	echo "$to"
done
# A line is the picture's path, the one it is made of, and the colours, by tabs; the
# last name takes the rest of the line, so every colour reaches recolour.lua.
tab=$(printf '\t')
cargo run -q -p kbve-registry --bin registry-gen -- . --recoloured | while IFS=$tab read -r to from colours; do
	source="$art/${from#/assets/items/}"
	for shape in "" .pack; do
		[ -z "$shape" ] || [ -f "${source%.png}$shape.aseprite" ] || continue
		out="apps/kbve/web/public${to%.png}$shape.png"
		aseprite -b --script-param from="${source%.png}$shape.aseprite" --script-param to="$out" --script-param colours="$colours" --script-param some="$shape" --script tools/item-art/recolour.lua
		echo "$out"
	done
done

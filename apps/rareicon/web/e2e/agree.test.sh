#!/bin/sh
# agree.sh passes on the tree as it is and fails on each way the two sides can
# drift, every one tried in a copy.
#
# Usage: sh apps/rareicon/web/e2e/agree.test.sh
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../../../.." && pwd)
files="apps/rareicon/web/e2e/agree.sh
apps/rareicon/web/astro/src/pages/play.astro
apps/rareicon/game/game-worker.js
apps/rareicon/game/src/offscreen/mod.rs
apps/rareicon/game/wasm.sh"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failed=0

fresh() {
    rm -rf "$work/tree"
    for file in $files; do
        mkdir -p "$work/tree/$(dirname "$file")"
        cp "$root/$file" "$work/tree/$file"
    done
}

# expect <pass|fail> <what> [<file> <sed expression>]
expect() {
    want=$1 what=$2
    fresh
    if [ $# -eq 4 ]; then
        sed -e "$4" "$work/tree/$3" > "$work/edited"
        if cmp -s "$work/edited" "$work/tree/$3"; then
            echo "FAIL $what: '$4' changed nothing in $3"
            failed=1
            return
        fi
        mv "$work/edited" "$work/tree/$3"
    fi
    if sh "$work/tree/apps/rareicon/web/e2e/agree.sh" > "$work/out" 2>&1; then got=pass; else got=fail; fi
    if [ "$got" = "$want" ]; then
        echo "ok   $what"
    else
        echo "FAIL $what: wanted $want, got $got"
        sed 's/^/     /' "$work/out"
        failed=1
    fi
}

page=apps/rareicon/web/astro/src/pages/play.astro
worker=apps/rareicon/game/game-worker.js
handed=apps/rareicon/game/src/offscreen/mod.rs
script=apps/rareicon/game/wasm.sh

expect pass "the tree as it is"
expect fail "the page has no element by the id it transfers" \
    "$page" 's|<canvas id="game"|<canvas id="screen"|'
expect fail "the page transfers an element it never looks up" \
    "$page" "s|const canvas = document.getElementById('game');|const canvas = document.querySelector('canvas');|"
expect fail "the game reads a global the worker never sets" \
    "$handed" 's|globalThis.__rareicon_canvas ??|globalThis.__rareicon_surface ??|'
expect fail "the worker sets the global from a field it never reads" \
    "$worker" 's|globalThis.__rareicon_canvas = canvas;|globalThis.__rareicon_canvas = surface;|'
expect fail "the page posts the canvas under another field" \
    "$page" 's|canvas: offscreen,|surface: offscreen,|'
expect fail "the WebGPU module is imported and not built" \
    "$script" 's|^build_one web,net "$out"$|: build_one web,net "$out"|'
expect fail "the WebGL2 module is imported and not built" \
    "$script" 's|build_one web-gl2,net "$out_gl2"|: build_one web-gl2,net "$out_gl2"|'
expect fail "the page imports a directory nothing builds" \
    "$page" "s|webgl2: './build-gl2/'|webgl2: './build-webgl/'|"
expect fail "the page's module table is unreadable" \
    "$page" "s|webgpu: './build/'|webgpu: base + 'build/'|"

[ "$failed" = "0" ] || exit 1
echo "agree.test.sh: all cases held"

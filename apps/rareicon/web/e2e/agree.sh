#!/bin/sh
# Do the compiled game and the page it is served on agree?
#
# The browser suite beside this asks the same question, and cannot ask it in
# CI: Playwright's Chromium has no WebGPU, so the loader stops at its own gate
# and the module is never imported. This needs no browser, no server and no
# GPU -- both sides are files in this repository -- which is why it is the one
# that runs on every build.
#
# Usage: sh apps/rareicon/web/e2e/agree.sh   (proved by agree.test.sh)
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../../../.." && pwd)
page="$root/apps/rareicon/web/astro/src/pages/play.astro"
worker="$root/apps/rareicon/game/game-worker.js"
handed="$root/apps/rareicon/game/src/offscreen/mod.rs"
script="$root/apps/rareicon/game/wasm.sh"

for file in "$page" "$worker" "$handed" "$script"; do
    [ -f "$file" ] || { echo "agree.sh: $file is missing" >&2; exit 1; }
done

fail() {
    echo "agree.sh: $1" >&2
    shift
    for line in "$@"; do echo "  $line" >&2; done
    exit 1
}

# ── Does the canvas the page hands over reach the game? ─────────────────────
#
# <canvas id> -> transferControlToOffscreen -> a field of the posted message
# -> a global set by game-worker.js -> offscreen::handed. A break anywhere
# leaves the game with no canvas and a page that never draws.

transfer=$(sed -n 's/.*const \([A-Za-z_][A-Za-z0-9_]*\) = \([A-Za-z_][A-Za-z0-9_]*\)\.transferControlToOffscreen().*/\1 \2/p' "$page" | head -1)
[ -n "$transfer" ] || fail "play.astro never calls transferControlToOffscreen()."
offscreen=${transfer% *}
element=${transfer#* }

id=$(sed -n "s/.*const $element = document\.getElementById('\([^']*\)').*/\1/p" "$page" | tail -1)
[ -n "$id" ] || fail "play.astro transfers '$element', which is not taken by getElementById."
grep -q "<canvas[^>]* id=[\"']$id[\"']" "$page" ||
    fail "play.astro transfers #$id and has no <canvas id=\"$id\">."

global=$(sed -n 's/.*return globalThis\.\([A-Za-z_][A-Za-z0-9_]*\) ?? null.*/\1/p' "$handed" | head -1)
[ -n "$global" ] || fail "offscreen/mod.rs reads no globalThis canvas."

field=$(sed -n "s/.*globalThis\.$global = \([A-Za-z_][A-Za-z0-9_]*\);.*/\1/p" "$worker" | head -1)
[ -n "$field" ] ||
    fail "the game reads globalThis.$global and game-worker.js never sets it." \
        "game:   apps/rareicon/game/src/offscreen/mod.rs" \
        "worker: apps/rareicon/game/game-worker.js"
grep -q "const {[^}]*[{ ,]$field[ ,}][^}]*} = event\.data" "$worker" ||
    fail "game-worker.js sets $global from '$field', which it does not read off the message."
grep -q "^ *$field: $offscreen,\$" "$page" ||
    fail "game-worker.js takes the canvas from '$field' and play.astro does not post '$field: $offscreen'." \
        "worker: apps/rareicon/game/game-worker.js" \
        "page:   apps/rareicon/web/astro/src/pages/play.astro"

echo "agree.sh: #$id is posted as '$field' and read by the game as globalThis.$global"

# ── Does every module the page imports get built? ───────────────────────────
#
# The page picks a renderer by choosing a directory to import from, and only
# wasm.sh decides whether that directory is written. `build-<x>` is written
# through `$out_<x>`, `build` through `$out`: that correspondence is the rule,
# rather than a second list that would agree with itself. One direction only:
# a module built and never imported is weight, not a broken release.
dirs=$(grep -o "[A-Za-z0-9_]*: *'\./[A-Za-z0-9-]*/'" "$page" | sed "s/.*'\.\/\([A-Za-z0-9-]*\)\/'/\1/" | sort -u)
case " $(echo $dirs) " in
    *' build '*) ;;
    *) fail "play.astro names no './build/' module directory; this check cannot read the page." ;;
esac

missing=0
for dir in $dirs; do
    case "$dir" in
        build) var=out ;;
        build-*) var=out_$(printf '%s' "${dir#build-}" | tr '-' '_') ;;
        *) continue ;;
    esac

    if ! grep -q "^ *build_one .*\"\$$var\"" "$script"; then
        echo "agree.sh: the page imports play/$dir/ and wasm.sh does not build it." >&2
        echo "  page:   apps/rareicon/web/astro/src/pages/play.astro   ./$dir/" >&2
        echo "  script: apps/rareicon/game/wasm.sh                       \$$var" >&2
        missing=1
    fi
done
[ "$missing" = "0" ] || exit 1

echo "agree.sh: every module the page imports ($(echo $dirs)) is one wasm.sh builds"

#!/bin/sh
# Plays the game through from its start menu after a change: the menu, the
# options, a War Sim battle and back, an adventure played about, then a solo
# world kept and continued (see `dev::playthrough`). Exits non-zero on the
# first step that fails; each step's line carries its worst frame.
#
# Usage: sh apps/rareicon/game/playthrough.sh
#
# Env:
#   PLAYTHROUGH_OUT   Where the log goes. Defaults to dist/rareicon/playthrough.
#   PLAYTHROUGH_GO_ON Set to play every step even after one fails.
#   CARGO_TARGET_DIR  Honoured, as cargo does.

set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
out=${PLAYTHROUGH_OUT:-$root/dist/rareicon/playthrough}
target=${CARGO_TARGET_DIR:-$root/dist/target}
mkdir -p "$out"

# The art is gitignored: a worktree takes the main checkout's.
pak=$root/apps/rareicon/game/assets.pak
if [ ! -f "$pak" ]; then
    main=$(cd "$(git -C "$root" rev-parse --git-common-dir)/.." && pwd)
    cp "$main/apps/rareicon/game/assets.pak" "$pak"
fi

cargo build --manifest-path "$root/Cargo.toml" --profile soak -p rareicon --features host,pack,clock

awake=""
command -v caffeinate > /dev/null && awake="caffeinate -d"
rm -f "$out/hitch.log"
# A home of its own, so the worlds it keeps and the settings it flips are not
# the player's.
home=$out/home
rm -rf "$home"
mkdir -p "$home"
want=1
[ -n "${PLAYTHROUGH_GO_ON:-}" ] && want=on
status=0
HOME="$home" \
    RAREICON_PLAYTHROUGH=$want \
    RAREICON_PLAY=menu \
    RAREICON_VSYNC=off \
    RAREICON_HITCH_LOG="$out/hitch.log" \
    $awake "$target/soak/rareicon" > "$out/game.log" 2>&1 || status=$?

sed 's/\x1b\[[0-9;]*m//g' "$out/game.log" | grep -o 'playthrough: .*' | grep -v 'playthrough:   ' | tee "$out/report.txt"
exit "$status"

#!/bin/sh
# Plays the game unattended and reports where its slow frames went.
#
# Builds the client with `clock`, so each slow frame names its systems, in the
# `soak` profile (release, thin LTO: minutes a change, not fifteen); plays it
# for the given seconds with nobody at the keys (see `dev::soak`); and
# summarises the hitch log.
#
# Usage: sh apps/rareicon/game/soak.sh [seconds]
#
# Env:
#   SOAK_OUT          Where the log and report go. Defaults to dist/rareicon/soak.
#   CARGO_TARGET_DIR  Honoured, as cargo does.
#   SOAK_MAX_LOAD     The one-minute load to wait to be under before playing. 6.
#   SOAK_WAIT         The most seconds to wait for it. 600.
#   RAREICON_SPAWN    Where the body starts, as the game reads it.

set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
seconds=${1:-150}
out=${SOAK_OUT:-$root/dist/rareicon/soak}
target=${CARGO_TARGET_DIR:-$root/dist/target}
mkdir -p "$out"

# The art is gitignored and lives in the main checkout only, so a worktree's
# own tree has none to play with. Not judged by the kit, which a worktree
# that packs art builds for itself and then plays with no other art at all.
assets=$root/apps/rareicon/game
if [ ! -f "$assets/assets/items/icons.png" ]; then
    assets=$(cd "$(git -C "$root" rev-parse --git-common-dir)/.." && pwd)/apps/rareicon/game
fi

cargo build --manifest-path "$root/Cargo.toml" --profile soak -p rareicon --features net,clock

# One soak on the machine at a time: two would each read the other's frames as
# their own. Sessions in other worktrees queue here, so the path is fixed:
# each session's TMPDIR is its own, and a lock under it held nobody else back.
lock=/tmp/rareicon-soak.lock
until mkdir "$lock" 2>/dev/null; do
    echo "soak: waiting for $(cat "$lock/who" 2>/dev/null || echo another soak)"
    sleep 10
done
trap 'rm -rf "$lock"' EXIT INT TERM
echo "$root" > "$lock/who"

# Other sessions' builds share this machine, and a soak played under them
# starves the client into rollbacks and reads their load as the game's. Wait
# for quiet, and say so when it never came.
max_load=${SOAK_MAX_LOAD:-6}
waited=0
busy=""
while :; do
    load=$(sysctl -n vm.loadavg | awk '{print $2}')
    awk -v l="$load" -v m="$max_load" 'BEGIN { exit !(l < m) }' && break
    if [ "$waited" -ge "${SOAK_WAIT:-600}" ]; then
        busy="BUSY MACHINE: load $load at the start, over $max_load -- compare with care"
        break
    fi
    echo "soak: load $load, waiting for under $max_load"
    sleep 15
    waited=$((waited + 15))
done

log=$out/hitch.log
rm -f "$log"
git -C "$root" log -1 --format='%h %s' > "$out/commit.txt"
git -C "$root" status --short --untracked-files=no -- apps/rareicon crates >> "$out/commit.txt"
uptime > "$out/load.txt"
# Vsync off, so a frame's length is what it spent rather than the display's
# refresh; a 60Hz screen still holds it to 16.7ms by the drawable.
# The display kept awake while it plays: one asleep takes its monitors away,
# and a window with no monitor closes and ends the soak half way.
awake=""
command -v caffeinate > /dev/null && awake="caffeinate -d"
BEVY_ASSET_ROOT="$assets" \
    RAREICON_SOAK="$seconds" \
    RAREICON_VSYNC=off \
    RAREICON_HITCH_LOG="$log" \
    $awake "$target/soak/rareicon" > "$out/game.log" 2>&1
uptime >> "$out/load.txt"

{
    echo "measured: $(cat "$out/commit.txt")"
    [ -n "$busy" ] && echo "$busy"
    played=$(grep -o 'soak: .*' "$out/game.log" | tail -1)
    echo "${played:-SOAK CUT SHORT: the game quit before its time -- see game.log}"
    python3 -I "$root/apps/rareicon/game/tools/soak.py" "$log" "$out/load.txt"
    # What the game warned of while it played, once each: a fallback it took,
    # a cache it outgrew, is a cost the frames alone do not name.
    echo
    echo "warnings:"
    sed 's/\x1b\[[0-9;]*m//g' "$out/game.log" | grep ' WARN ' | sed 's/^[^ ]* *WARN *//; s/[a-z_]*{[^}]*}: //' \
        | sort | uniq -c | sort -rn | head -10 | sed 's/^/  /'
} | tee "$out/report.txt"

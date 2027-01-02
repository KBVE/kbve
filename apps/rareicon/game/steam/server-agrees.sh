#!/usr/bin/env bash
set -euo pipefail

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../../.." && pwd)
url=${RAREICON_VERSION_URL:-https://wss.rareicon.com/version}

ours=$(sed -n 's/^pub const PROTOCOL_ID: u64 = 0x\([0-9A-Fa-f_]*\);$/\1/p' \
    "$root/crates/mmorpg_net/src/dim2.rs" | tr -d _ | tr 'A-F' 'a-f')
[ ${#ours} -eq 16 ] || { echo "server-agrees.sh: no PROTOCOL_ID in dim2.rs" >&2; exit 1; }

answer=$(curl -fsS --retry 5 --retry-all-errors --max-time 20 "$url")
theirs=$(printf '%s' "$answer" | sed -n 's/.*"protocol" *: *"\([0-9a-f]*\)".*/\1/p')
if [ "$ours" != "$theirs" ]; then
    echo "server-agrees.sh: this game speaks $ours and the live server speaks ${theirs:-nothing}: $answer" >&2
    echo "Every player would be turned away. Put the server live first, then run this job again." >&2
    exit 1
fi
echo "==> the live server speaks $ours too"

#!/bin/sh
# Writes this machine's tunnel config from the inventory and the private key
# `wg:join` left here. The whole network routes through the hub; the keepalive
# keeps a home router's NAT mapping open so the hub can reach back in.
#
#   moon run wg:config -- <name>
#   sudo wg-quick up ~/.config/kbve/wg/kbve.conf
#
# Reads the inventory at WG_INVENTORY, or the example in this folder.
set -eu

HERE=$(dirname "$0")
INVENTORY=${WG_INVENTORY:-$HERE/inventory.toml}
KEYS=${KBVE_WG_DIR:-$HOME/.config/kbve/wg}

NAME=${1:-}
if [ -z "$NAME" ]; then
    echo "usage: moon run wg:config -- <name>" >&2
    exit 2
fi
if [ ! -r "$KEYS/$NAME.key" ]; then
    echo "wg: no key at $KEYS/$NAME.key; run 'moon run wg:join -- $NAME' on this machine first" >&2
    exit 1
fi

sh "$HERE/check.sh"

ROWS=$(sh "$HERE/read.sh" "$INVENTORY")
ADDRESS=$(printf '%s\n' "$ROWS" | awk -F '\t' -v n="$NAME" '$1 == "member" && $2 == n { print $3 }')
if [ -z "$ADDRESS" ]; then
    echo "wg: \"$NAME\" is not a member in the inventory; add the entry wg:join printed" >&2
    exit 1
fi
HUB=$(printf '%s\n' "$ROWS" | awk -F '\t' '$1 == "hub" { print $4 "\t" $6; exit }')
if [ -z "$HUB" ]; then
    echo "wg: the inventory has no [[hub]] yet" >&2
    exit 1
fi
RANGE=$(printf '%s\n' "$ROWS" | awk -F '\t' '$1 == "network" { print $5 }')

OUT=$KEYS/kbve.conf
umask 077
cat >"$OUT" <<EOF
[Interface]
PrivateKey = $(cat "$KEYS/$NAME.key")
Address = $ADDRESS/32

[Peer]
PublicKey = $(printf '%s' "$HUB" | cut -f1)
Endpoint = $(printf '%s' "$HUB" | cut -f2)
AllowedIPs = $RANGE
PersistentKeepalive = 25
EOF

echo "wg: wrote $OUT"
echo "wg: bring it up with 'sudo wg-quick up $OUT', or import it into the WireGuard app"

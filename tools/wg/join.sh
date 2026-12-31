#!/bin/sh
# Makes this machine's key pair and prints the entry that joins it to the
# network, with the next address nobody has held. The private key stays in
# ~/.config/kbve/wg; only the printed public half goes into the inventory.
#
#   moon run wg:join -- <name>
#
# Reads the inventory at WG_INVENTORY, or the example in this folder.
set -eu

HERE=$(dirname "$0")
INVENTORY=${WG_INVENTORY:-$HERE/inventory.toml}
KEYS=${KBVE_WG_DIR:-$HOME/.config/kbve/wg}

NAME=${1:-}
if [ -z "$NAME" ]; then
    echo "usage: moon run wg:join -- <name>" >&2
    exit 2
fi

if ! command -v wg >/dev/null 2>&1; then
    echo "wg: wireguard-tools is not installed (brew install wireguard-tools)" >&2
    exit 1
fi

sh "$HERE/check.sh"

if sh "$HERE/read.sh" "$INVENTORY" | awk -F '\t' -v n="$NAME" '$2 == n { found = 1 } END { exit !found }'; then
    echo "wg: \"$NAME\" is already in the inventory" >&2
    exit 1
fi

ADDRESS=$(sh "$HERE/read.sh" "$INVENTORY" | awk -F '\t' '
    $1 == "block" && $2 == "members" { p = $5; sub(/\.0\/24$/, "", p) }
    { held[$3] = 1 }
    END {
        for (i = 2; i <= 254; i++) if (!((p "." i) in held)) { print p "." i; exit }
        exit 1
    }
') || {
    echo "wg: the members block is full" >&2
    exit 1
}

mkdir -p "$KEYS"
KEY=$KEYS/$NAME.key
if [ -e "$KEY" ]; then
    echo "wg: $KEY already exists; reusing it" >&2
else
    (umask 077 && wg genkey >"$KEY")
fi

cat <<EOF
Add to $INVENTORY and commit:

[[member]]
name = "$NAME"
address = "$ADDRESS"
public_key = "$(wg pubkey <"$KEY")"
EOF

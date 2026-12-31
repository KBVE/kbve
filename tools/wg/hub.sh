#!/bin/sh
# Writes the hub's peer list from the inventory, as a Talos patch that
# replaces wg0's peers outright. A strategic-merge patch appends to that list,
# so applying it twice would duplicate every peer; a replace can be applied as
# often as the inventory changes.
#
#   sh tools/wg/hub.sh           write the peer list
#   sh tools/wg/hub.sh --check   fail if the committed file is out of date
#
# The peer list goes to WG_PEERS_PATCH, default
# kube/talos/patches/wireguard-wg0-peers.yaml, and is written from the
# inventory at WG_INVENTORY, or the example in this folder.
set -eu

HERE=$(dirname "$0")
INVENTORY=${WG_INVENTORY:-$HERE/inventory.toml}
OUT=${WG_PEERS_PATCH:-kube/talos/patches/wireguard-wg0-peers.yaml}

# wg0's position in the node's machine.network.interfaces, after its physical NIC.
WG0_INDEX=1

render() {
    sh "$HERE/read.sh" "$INVENTORY" | WG_PEERS_PATCH="$OUT" awk -F '\t' -v index_="$WG0_INDEX" '
        BEGIN { out_ = ENVIRON["WG_PEERS_PATCH"] }
        $1 == "hub" && hub == "" { hub = $3 }
        $1 == "member" { n++; name[n] = $2; address[n] = $3; key[n] = $4 }
        END {
            print "## Written by `moon run wg:hub` from the tools/wg inventory; do not edit."
            print "## Public keys only. Apply after any change to the inventory'"'"'s members:"
            print "##   talosctl -n " hub " patch machineconfig --patch @" out_
            print "- op: replace"
            print "  path: /machine/network/interfaces/" index_ "/wireguard/peers"
            print "  value:"
            for (i = 1; i <= n; i++) {
                print "      ## " name[i]
                print "      - publicKey: " key[i]
                print "        allowedIPs:"
                print "            - " address[i] "/32"
            }
        }
    '
}

WG_CHECKING_PEERS=1 sh "$HERE/check.sh" >/dev/null

PEERS=$(render)

if [ "${1:-}" = "--check" ]; then
    if ! printf '%s\n' "$PEERS" | cmp -s - "$OUT"; then
        echo "wg: $OUT is out of date with the inventory; run 'moon run wg:hub'" >&2
        exit 1
    fi
    exit 0
fi

if [ -n "${WG_PEERS_PATCH:-}" ] && [ -z "${WG_INVENTORY:-}" ]; then
    echo "wg: WG_PEERS_PATCH is set but WG_INVENTORY is not, so this would write the example peers" >&2
    exit 1
fi

if [ ! -d "$(dirname "$OUT")" ]; then
    echo "wg: $(dirname "$OUT") does not exist; set WG_PEERS_PATCH to where the peer list goes" >&2
    exit 1
fi

printf '%s\n' "$PEERS" >"$OUT"
echo "wg: wrote $OUT"

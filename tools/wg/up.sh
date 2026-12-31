#!/bin/sh
# Brings this machine's tunnel up unless the hub already answers through it.
# The test is the kube API on the hub, since that is what goes dark without it.
#
#   moon run wg:up
#
# The hub is the one in the inventory at WG_INVENTORY, or the example in this
# folder.
set -eu

HERE=$(dirname "$0")
INVENTORY=${WG_INVENTORY:-$HERE/inventory.toml}
if [ -z "${WG_INVENTORY:-}" ]; then
    echo "wg: set WG_INVENTORY; the example inventory's hub is not a real one" >&2
    exit 1
fi
CONF=${KBVE_WG_CONF:-${KBVE_WG_DIR:-$HOME/.config/kbve/wg}/kbve.conf}
HUB=$(sh "$HERE/read.sh" "$INVENTORY" | awk -F '\t' '$1 == "hub" { print $3; exit }')
if [ -z "$HUB" ]; then
    echo "wg: the inventory has no [[hub]] to bring the tunnel up to" >&2
    exit 1
fi

reachable() {
    nc -z -w 3 "$HUB" 6443 >/dev/null 2>&1
}

if reachable; then
    echo "wg: up, $HUB answers"
    exit 0
fi
if [ ! -r "$CONF" ]; then
    echo "wg: no config at $CONF; run 'moon run wg:config -- <name>' first" >&2
    exit 1
fi

# A tunnel left up with a stale endpoint answers nothing; restart it.
if sudo wg show 2>/dev/null | grep -q .; then
    sudo wg-quick down "$CONF" >/dev/null 2>&1 || true
fi
sudo wg-quick up "$CONF"

i=0
while [ $i -lt 5 ]; do
    if reachable; then
        echo "wg: up, $HUB answers"
        exit 0
    fi
    i=$((i + 1))
    sleep 1
done
echo "wg: tunnel is up but $HUB does not answer on 6443; check the hub's peer list (moon run wg:hub)" >&2
exit 1

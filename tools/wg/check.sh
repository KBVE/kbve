#!/bin/sh
# Fails naming every entry in inventory.toml that would break the network: an
# address outside its block or handed out twice, a retired address reused, a
# name DNS would refuse, a key that is not a WireGuard key.
#
# The network is the inventory's own: its [network] range, a /16 like
# 10.200.0.0/16, with every block a /24 inside it and every address inside a
# block. Checks the inventory named as the first argument, else the one at
# WG_INVENTORY, else the example in this folder.
set -eu

HERE=$(dirname "$0")
INVENTORY=${1:-${WG_INVENTORY:-$HERE/inventory.toml}}

sh "$HERE/read.sh" "$INVENTORY" | awk -F '\t' '
    function fail(why) { printf "wg: %s\n", why > "/dev/stderr"; bad = 1 }
    function is_byte(s) { return s ~ /^([0-9]|[1-9][0-9]|1[0-9][0-9]|2[0-4][0-9]|25[0-5])$/ }
    # "A.B.0.0/16" is "A.B"; anything else is "".
    function prefix16(range,   o) {
        if (split(range, o, "[./]") != 5 || !is_byte(o[1]) || !is_byte(o[2])) return ""
        if (o[3] != "0" || o[4] != "0" || o[5] != "16") return ""
        return o[1] "." o[2]
    }
    # "A.B.C.0/24" inside the /16 is "A.B.C"; anything else is "".
    function prefix24(range,   o) {
        if (split(range, o, "[./]") != 5 || (o[1] "." o[2]) != base) return ""
        if (!is_byte(o[3]) || o[4] != "0" || o[5] != "24") return ""
        return o[1] "." o[2] "." o[3]
    }
    function octet(address) { n = split(address, o, "."); return n == 4 ? o[4] + 0 : -1 }
    function net(address,   p) { p = address; sub(/\.[0-9]+$/, "", p); return p }
    function valid_ip(address,   o) {
        return split(address, o, ".") == 4 && (o[1] "." o[2]) == base && is_byte(o[3]) && is_byte(o[4])
    }

    { rows[NR] = $0 }
    END {
        # Blocks and addresses are judged against the range, so it comes first.
        for (i = 1; i <= NR; i++) {
            split(rows[i], r, "\t")
            if (r[1] != "network") continue
            if (networks++) { fail("[network] is given twice"); continue }
            range = r[5]
            base = prefix16(range)
            if (base == "") fail("the network range is \"" range "\", and it must be a /16 like 10.200.0.0/16")
        }
        if (!networks) fail("the inventory has no [network] table")
        if (base == "") exit 1

        for (i = 1; i <= NR; i++) {
            split(rows[i], r, "\t")
            if (r[1] != "block") continue
            p = prefix24(r[5])
            if (p == "") fail("block " r[2] " is " r[5] ", not a /24 inside " range)
            else if (p in block_of) fail("blocks " block_of[p] " and " r[2] " are both " r[5])
            if (r[2] in block) fail("block " r[2] " is named twice")
            block[r[2]] = p; block_of[p] = r[2]
        }

        for (i = 1; i <= NR; i++) {
            split(rows[i], r, "\t")
            t = r[1]; name = r[2]; address = r[3]; key = r[4]
            if (t == "network" || t == "block") continue
            if (t != "hub" && t != "member" && t != "retired") { fail("[[" t "]] is not a table the inventory has"); continue }

            # Lengths are counted apart from the patterns: older mawk has no {n} intervals.
            if (name !~ /^[a-z][a-z0-9-]*[a-z0-9]$/ || length(name) > 32)
                fail(t " \"" name "\": a name is lowercase letters, digits and dashes, starting with a letter")
            else if (name in named) fail("\"" name "\" is named twice")
            named[name] = 1

            if (!valid_ip(address)) { fail(t " " name ": " address " is not an address in " range); continue }
            if (address in holder) fail(address " is held by both " holder[address] " and " name)
            holder[address] = name

            if (t == "retired") { continue }

            if (length(key) != 44 || key !~ /^[A-Za-z0-9+\/]+[AEIMQUYcgkosw048]=$/)
                fail(t " " name ": public_key is not a WireGuard public key")

            if (t == "hub") {
                if (!(r[7] in block)) { fail("hub " name ": block \"" r[7] "\" is not a [[block]]"); continue }
                if (address != block[r[7]] ".1") fail("hub " name ": a block hub is .1, so " block[r[7]] ".1, not " address)
                if (r[6] !~ /^[^:]+:[0-9]+$/) fail("hub " name ": endpoint is host:port, not " r[6])
            } else {
                if (net(address) != block["members"]) fail("member " name ": " address " is outside the members block")
                else if (octet(address) < 2 || octet(address) > 254) fail("member " name ": members start at .2 and end at .254; .1 is the hub")
            }
        }
        exit bad
    }
'

# A peer list behind the inventory would leave a new member's tunnel dead. It is
# written from the inventory this checked, so it is compared only when no other
# inventory was named, and only where the peer list is.
PEERS=${WG_PEERS_PATCH:-kube/talos/patches/wireguard-wg0-peers.yaml}
if [ -z "${WG_CHECKING_PEERS:-}" ] && [ $# -eq 0 ]; then
    if [ -e "$PEERS" ]; then
        sh "$HERE/hub.sh" --check
    else
        echo "wg: no peer list at $PEERS, so it is not checked against the inventory" >&2
    fi
fi

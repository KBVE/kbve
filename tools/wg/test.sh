#!/bin/sh
# Tests for the inventory check and the scripts that read the inventory, on
# inventories built here from invented values: no network, no cluster. `wg`, `nc`
# and `curl` are stubs on a PATH of their own; the dns.sh case also needs jq and
# is skipped without it.
#
#   sh tools/wg/test.sh
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
WORK=$(mktemp -d "${TMPDIR:-/tmp}/wg-test.XXXXXX")
trap 'rm -rf "$WORK"' EXIT

mkdir "$WORK/bin" "$WORK/keys"
PATH="$WORK/bin:$PATH"
unset WG_INVENTORY WG_CHECKING_PEERS WG_DNS_ZONE KBVE_WG_DIR KBVE_WG_CONF
export WG_PEERS_PATCH="$WORK/no-peers.yaml"

PASSED=0
FAILED=0
ok() { PASSED=$((PASSED + 1)); }
bad() { FAILED=$((FAILED + 1)); printf 'not ok: %s\n' "$1" >&2; }

# has <what> <file> <text>
has() {
    if grep -F -- "$3" "$2" >/dev/null 2>&1; then
        ok
    else
        bad "$1: no \"$3\" in:"
        sed 's/^/    | /' "$2" >&2
    fi
}

# lacks <what> <file> <text>
lacks() {
    if grep -F -- "$3" "$2" >/dev/null 2>&1; then bad "$1: \"$3\" is in $2"; else ok; fi
}

# A format-valid public key made of digits, so nothing here looks like a real one.
key() { printf 'a%041dA=' "$1"; }

# inventory <A.B>: a valid inventory on the /16 A.B.0.0/16.
inventory() {
    cat <<EOF
[network]
range = "$1.0.0/16"
zone = "wg.example.test"
port = 51820

[[block]]
name = "members"
range = "$1.0.0/24"

[[block]]
name = "site"
range = "$1.1.0/24"

[[hub]]
name = "hub"
block = "members"
address = "$1.0.1"
endpoint = "203.0.113.10:51820"
public_key = "$(key 1)"

[[member]]
name = "laptop-a"
address = "$1.0.2"
public_key = "$(key 2)"

[[member]]
name = "server-b"
address = "$1.0.3"
public_key = "$(key 3)"

[[retired]]
name = "old-box"
address = "$1.0.9"
EOF
}

# rejects <what> <inventory> <text>: check.sh fails the inventory, saying <text>.
rejects() {
    if sh "$HERE/check.sh" "$2" >"$WORK/out" 2>&1; then
        bad "$1: accepted"
    else
        has "$1" "$WORK/out" "$3"
    fi
}

# variant <name> <sed script>: the example network with the script applied.
variant() { inventory 10.200 | sed "$2" >"$WORK/$1.toml"; }

inventory 10.200 >"$WORK/base.toml"
inventory 10.201 >"$WORK/other-range.toml"

# The range is the inventory's, not a constant.
if sh "$HERE/check.sh" "$HERE/inventory.toml" >"$WORK/out" 2>&1; then ok; else bad "the inventory in this folder fails"; fi
if sh "$HERE/check.sh" "$WORK/other-range.toml" >"$WORK/out" 2>&1; then ok; else bad "a /16 other than the example's fails"; fi

variant not-a-16 's|^range = "10.200.0.0/16"|range = "10.200.0.0/24"|'
rejects "a range that is not a /16" "$WORK/not-a-16.toml" 'must be a /16'
variant no-network '/^\[network\]/,/^port/d'
rejects "no [network] table" "$WORK/no-network.toml" 'no [network] table'
variant block-outside 's|^range = "10.200.1.0/24"|range = "10.201.1.0/24"|'
rejects "a block outside the range" "$WORK/block-outside.toml" 'not a /24 inside 10.200.0.0/16'
variant address-outside 's|"10.200.0.2"|"10.201.0.2"|'
rejects "an address outside the range" "$WORK/address-outside.toml" 'not an address in 10.200.0.0/16'
variant other-block 's|"10.200.0.2"|"10.200.1.2"|'
rejects "a member outside the members block" "$WORK/other-block.toml" 'outside the members block'

# What the check did before the range moved into the inventory.
variant twice 's|"10.200.0.3"|"10.200.0.2"|'
rejects "an address handed out twice" "$WORK/twice.toml" 'is held by both'
variant retired 's|"10.200.0.3"|"10.200.0.9"|'
rejects "a retired address reused" "$WORK/retired.toml" 'held by both server-b and old-box'
variant name 's|"server-b"|"Server_B"|'
rejects "a name DNS would refuse" "$WORK/name.toml" 'a name is lowercase letters'
variant key "s|$(key 3)|$(printf 'a%041dB=' 3)|"
rejects "a key that is not a WireGuard key" "$WORK/key.toml" 'not a WireGuard public key'
variant hub-address 's|^address = "10.200.0.1"|address = "10.200.0.7"|'
rejects "a hub that is not .1" "$WORK/hub-address.toml" 'a block hub is .1'
variant endpoint 's|"203.0.113.10:51820"|"203.0.113.10"|'
rejects "an endpoint without a port" "$WORK/endpoint.toml" 'endpoint is host:port'
variant table 's|^\[\[retired\]\]|[[peer]]|'
rejects "a table the inventory does not have" "$WORK/table.toml" 'is not a table the inventory has'

# WG_INVENTORY names the inventory every script reads.
if WG_INVENTORY="$WORK/not-a-16.toml" sh "$HERE/check.sh" >"$WORK/out" 2>&1; then bad "check.sh ignored WG_INVENTORY"; else ok; fi
has "check.sh reads WG_INVENTORY" "$WORK/out" 'must be a /16'

# The peer list is written from the inventory, and check.sh compares it where
# there is one.
PEERS=$WORK/peers.yaml
WG_INVENTORY="$WORK/base.toml" WG_PEERS_PATCH="$PEERS" sh "$HERE/hub.sh" >/dev/null
has "hub.sh names the hub the inventory has" "$PEERS" 'talosctl -n 10.200.0.1 patch'
has "hub.sh lists the members" "$PEERS" '- 10.200.0.3/32'
lacks "hub.sh leaves the retired address out" "$PEERS" '10.200.0.9'
if WG_INVENTORY="$WORK/base.toml" WG_PEERS_PATCH="$PEERS" sh "$HERE/check.sh" >"$WORK/out" 2>&1; then ok; else bad "check.sh refused a current peer list"; fi
{
    inventory 10.200
    printf '\n[[member]]\nname = "desktop-c"\naddress = "10.200.0.4"\npublic_key = "%s"\n' "$(key 4)"
} >"$WORK/grown.toml"
if WG_INVENTORY="$WORK/grown.toml" WG_PEERS_PATCH="$PEERS" sh "$HERE/check.sh" >"$WORK/out" 2>&1; then bad "check.sh passed a stale peer list"; else ok; fi
has "check.sh names a stale peer list" "$WORK/out" 'out of date with the inventory'
sh "$HERE/check.sh" >"$WORK/out" 2>&1
has "check.sh says when there is no peer list" "$WORK/out" 'no peer list at'
sh "$HERE/check.sh" "$WORK/base.toml" >"$WORK/out" 2>&1
lacks "check.sh is quiet about the peer list for an inventory it was handed" "$WORK/out" 'no peer list'
if WG_INVENTORY="$WORK/base.toml" WG_PEERS_PATCH="$WORK/missing/peers.yaml" sh "$HERE/hub.sh" >"$WORK/out" 2>&1; then bad "hub.sh wrote into a directory that is not there"; else ok; fi
has "hub.sh says where the peer list goes" "$WORK/out" 'set WG_PEERS_PATCH'
cp "$PEERS" "$WORK/kept.yaml"
if WG_PEERS_PATCH="$WORK/kept.yaml" sh "$HERE/hub.sh" >"$WORK/out" 2>&1; then bad "hub.sh wrote the example peers over a named list"; else ok; fi
if cmp -s "$PEERS" "$WORK/kept.yaml"; then ok; else bad "hub.sh changed the list it refused"; fi
if sh "$HERE/up.sh" >"$WORK/out" 2>&1; then bad "up.sh took the example hub for a real one"; else ok; fi
has "up.sh asks for an inventory" "$WORK/out" 'set WG_INVENTORY'

# config.sh, up.sh and join.sh take the hub and the next address from it too.
key 9 >"$WORK/keys/laptop-a.key"
KBVE_WG_DIR="$WORK/keys" WG_INVENTORY="$WORK/other-range.toml" sh "$HERE/config.sh" laptop-a >/dev/null 2>&1
has "config.sh routes the inventory's range" "$WORK/keys/kbve.conf" 'AllowedIPs = 10.201.0.0/16'
has "config.sh gives the member its address" "$WORK/keys/kbve.conf" 'Address = 10.201.0.2/32'
has "config.sh peers with the hub's key" "$WORK/keys/kbve.conf" "PublicKey = $(key 1)"

printf '#!/bin/sh\necho "$*" >"%s/nc.args"\n' "$WORK" >"$WORK/bin/nc"
chmod +x "$WORK/bin/nc"
WG_INVENTORY="$WORK/other-range.toml" sh "$HERE/up.sh" >"$WORK/out" 2>&1
has "up.sh asks the hub the inventory has" "$WORK/nc.args" '10.201.0.1 6443'
has "up.sh reports it" "$WORK/out" 'up, 10.201.0.1 answers'

cat >"$WORK/bin/wg" <<EOF
#!/bin/sh
case "\$1" in
    genkey) echo "private-half-for-tests" ;;
    pubkey) cat >/dev/null; echo "$(key 4)" ;;
esac
EOF
chmod +x "$WORK/bin/wg"
KBVE_WG_DIR="$WORK/keys" WG_INVENTORY="$WORK/base.toml" sh "$HERE/join.sh" desktop-c >"$WORK/out" 2>&1
has "join.sh hands out the next free address" "$WORK/out" 'address = "10.200.0.4"'
has "join.sh prints the public half" "$WORK/out" "public_key = \"$(key 4)\""

# dns.sh's dry run against a curl that answers from memory.
if command -v jq >/dev/null 2>&1; then
    cat >"$WORK/bin/curl" <<'EOF'
#!/bin/sh
echo "$*" >>"$CURL_LOG"
case "$*" in
    *"/zones?name="*) echo '{"result":[{"id":"zone1"}]}' ;;
    *) echo '{"result":[]}' ;;
esac
EOF
    chmod +x "$WORK/bin/curl"
    CURL_LOG="$WORK/curl.log" CLOUDFLARE_API_TOKEN=token-for-tests WG_INVENTORY="$WORK/base.toml" \
        sh "$HERE/dns.sh" >"$WORK/out" 2>&1
    has "dns.sh finds the Cloudflare zone from the inventory's zone" "$WORK/curl.log" 'zones?name=example.test'
    has "dns.sh wants a record per member" "$WORK/out" '+ laptop-a.wg.example.test 10.200.0.2'
    has "dns.sh wants one for the hub" "$WORK/out" '+ hub.wg.example.test 10.200.0.1'
    lacks "dns.sh changes nothing without --apply" "$WORK/curl.log" 'POST'
    if WG_DNS_ZONE=wg.example.test CURL_LOG="$WORK/curl.log" CLOUDFLARE_API_TOKEN=token-for-tests \
        WG_INVENTORY="$WORK/base.toml" sh "$HERE/dns.sh" --apply >"$WORK/out" 2>&1; then bad "dns.sh took over a whole Cloudflare zone"; else ok; fi
    has "dns.sh wants a name below the zone" "$WORK/out" 'must be a name below'
else
    echo "skip: dns.sh needs jq" >&2
fi

printf 'wg: %d passed, %d failed\n' "$PASSED" "$FAILED"
[ "$FAILED" -eq 0 ]

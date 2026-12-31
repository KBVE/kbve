#!/bin/sh
# Makes Cloudflare's records under the inventory's zone match the inventory: one
# A record per hub and member, unproxied, and nothing else. Shows the difference
# and changes nothing unless given --apply.
#
#   CLOUDFLARE_API_TOKEN=… moon run wg:dns
#   CLOUDFLARE_API_TOKEN=… moon run wg:dns -- --apply
#
# The token needs DNS edit on the Cloudflare zone that holds the inventory's
# zone: that zone name minus its first label (wg.example.test -> example.test),
# or WG_DNS_ZONE when it is not. The token is read from the environment and
# never printed. Reads the inventory at WG_INVENTORY, or the example in this
# folder.
set -eu

HERE=$(dirname "$0")
INVENTORY=${WG_INVENTORY:-$HERE/inventory.toml}
APPLY=false
[ "${1:-}" = "--apply" ] && APPLY=true

if [ -z "${CLOUDFLARE_API_TOKEN:-}" ]; then
    echo "wg: CLOUDFLARE_API_TOKEN is not set" >&2
    exit 1
fi

sh "$HERE/check.sh"

API=https://api.cloudflare.com/client/v4
cf() {
    method=$1
    shift
    curl -fsS -X "$method" -H "Authorization: Bearer $CLOUDFLARE_API_TOKEN" \
        -H 'Content-Type: application/json' "$@"
}

SUFFIX=$(awk -F '"' '/^zone *=/ { print $2; exit }' "$INVENTORY")
ZONE_NAME=${WG_DNS_ZONE:-${SUFFIX#*.}}
# Everything under SUFFIX that the inventory lacks is deleted, so it may not be the whole zone.
case $SUFFIX in
*."$ZONE_NAME") ;;
*)
    echo "wg: the inventory's zone ($SUFFIX) must be a name below $ZONE_NAME" >&2
    exit 1
    ;;
esac
ZONE=$(cf GET "$API/zones?name=$ZONE_NAME" | jq -r '.result[0].id')
if [ -z "$ZONE" ] || [ "$ZONE" = null ]; then
    echo "wg: the token cannot see the $ZONE_NAME zone" >&2
    exit 1
fi

WANT=$(sh "$HERE/read.sh" "$INVENTORY" | awk -F '\t' -v s="$SUFFIX" '
    $1 == "hub" || $1 == "member" { print $2 "." s "\t" $3 }' | sort)
HAVE=$(cf GET "$API/zones/$ZONE/dns_records?type=A&per_page=500&name.endswith=.$SUFFIX" |
    jq -r '.result[] | [.name, .content, .id] | @tsv' | sort)

printf '%s\n' "$WANT" | while IFS="$(printf '\t')" read -r name address; do
    [ -n "$name" ] || continue
    row=$(printf '%s\n' "$HAVE" | awk -F '\t' -v n="$name" '$1 == n')
    body=$(jq -nc --arg n "$name" --arg a "$address" \
        '{type: "A", name: $n, content: $a, ttl: 300, proxied: false}')
    if [ -z "$row" ]; then
        echo "+ $name $address"
        if $APPLY; then cf POST "$API/zones/$ZONE/dns_records" --data "$body" >/dev/null; fi
    elif [ "$(printf '%s' "$row" | cut -f2)" != "$address" ]; then
        echo "~ $name $(printf '%s' "$row" | cut -f2) -> $address"
        if $APPLY; then cf PUT "$API/zones/$ZONE/dns_records/$(printf '%s' "$row" | cut -f3)" --data "$body" >/dev/null; fi
    fi
done

printf '%s\n' "$HAVE" | while IFS="$(printf '\t')" read -r name address id; do
    [ -n "$name" ] || continue
    if ! printf '%s\n' "$WANT" | awk -F '\t' -v n="$name" '$1 == n { found = 1 } END { exit !found }'; then
        echo "- $name $address"
        if $APPLY; then cf DELETE "$API/zones/$ZONE/dns_records/$id" >/dev/null; fi
    fi
done

$APPLY || echo "wg: dry run; nothing changed. Add --apply to make it so."

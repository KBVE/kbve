#!/bin/sh
# Prints inventory.toml as one tab-separated line per table:
#
#   <table> <name> <address> <public_key> <range> <endpoint> <block>
#
# with `-` for a field the table leaves out. Only the subset of TOML the
# inventory uses: `[table]`, `[[table]]` and `key = "string"` or `key = number`.
set -eu

INVENTORY=${1:-${WG_INVENTORY:-tools/wg/inventory.toml}}

awk '
    function flush() {
        if (table != "")
            printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n", table,
                f["name"], f["address"], f["public_key"], f["range"],
                f["endpoint"], f["block"]
        split("name address public_key range endpoint block", keys, " ")
        for (i in keys) f[keys[i]] = "-"
    }
    BEGIN { table = ""; flush() }
    /^[ \t]*(#|$)/ { next }
    /^\[\[[a-z]+\]\][ \t]*$/ { flush(); table = $0; gsub(/[][ \t]/, "", table); next }
    /^\[[a-z]+\][ \t]*$/ { flush(); table = $0; gsub(/[][ \t]/, "", table); next }
    /^[a-z_]+[ \t]*=/ {
        key = $0; sub(/[ \t]*=.*/, "", key)
        value = $0; sub(/^[^=]*=[ \t]*/, "", value); sub(/[ \t]+#.*$/, "", value)
        gsub(/^"|"$/, "", value)
        f[key] = value
        next
    }
    { printf "inventory: line %d is not something this reads: %s\n", NR, $0 > "/dev/stderr"; bad = 1 }
    END { flush(); exit bad }
' "$INVENTORY"

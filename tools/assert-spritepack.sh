#!/bin/sh
# Is this file a spritepack container?
#
# Four bytes and a size. Not a substitute for `spritepack check`, which
# decodes every sheet -- this runs in a job image with no Rust and exists to
# catch the one failure that is cheap to make and expensive to discover: a
# download that returned something other than the file, saved under its name.
# An HTML error page and a JSON refusal both fail here in a second, rather
# than reaching the compiler twenty minutes in as a container that is not one.
set -eu

pak=${1:?usage: assert-spritepack.sh <file>}

[ -f "$pak" ] || { echo "assert-spritepack: $pak does not exist" >&2; exit 1; }

magic=$(dd if="$pak" bs=1 count=4 2>/dev/null || true)
if [ "$magic" != "SPAK" ]; then
    echo "assert-spritepack: $pak does not start with SPAK." >&2
    echo "  It is $(wc -c < "$pak" | tr -d ' ') bytes beginning:" >&2
    head -c 200 "$pak" >&2 2>/dev/null || true
    echo "" >&2
    exit 1
fi

echo "assert-spritepack: $pak is a container ($(wc -c < "$pak" | tr -d ' ') bytes)"

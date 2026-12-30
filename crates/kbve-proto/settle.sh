#!/bin/sh
# Makes src/gen equal to .gen while other crates may be compiling it: a changed
# file is renamed into place, an unchanged one is left alone, and what .gen
# lacks goes last, after the mod.rs that stopped naming it.
# Usage: settle.sh <rendered dir> <live dir>
set -eu

from=$1
to=$2
if [ ! -s "$from/mod.rs" ]; then
    echo "settle.sh: $from holds no mod.rs, so $to is left as it is" >&2
    exit 1
fi

place() {
    cmp -s "$from/$1" "$to/$1" && return
    mkdir -p "$(dirname "$to/$1")"
    cp "$from/$1" "$to/$1.new"
    mv -f "$to/$1.new" "$to/$1"
}

(cd "$from" && find . -type f ! -path ./mod.rs) | while IFS= read -r file; do
    place "$file"
done
place mod.rs
(cd "$to" && find . -type f) | while IFS= read -r file; do
    [ -f "$from/$file" ] || rm -f "$to/$file"
done
find "$to" -mindepth 1 -type d -empty -delete

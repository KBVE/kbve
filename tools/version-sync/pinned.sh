#!/bin/sh
# pinned.sh <tool> <command...>    runs the command with the pinned tool first on
#                                  PATH, or fails if PATH holds none
# For deno: moon puts ~/.deno/bin ahead of the pinned one.
set -eu

[ $# -ge 2 ] || { echo 'usage: pinned.sh <tool> <command...>' >&2; exit 2; }

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
tool=$1
shift

pin=$(sed -n "s/^$tool = \"\\([^\"]*\\)\".*/\\1/p" "$root/.prototools" | head -1)
[ -n "$pin" ] || { echo "pinned: .prototools has no pin for $tool" >&2; exit 2; }

version_of() { "$1" --version 2>/dev/null | sed -n '1s/^[^0-9]*\([0-9][^ ]*\).*/\1/p'; }

stop() {
    echo "pinned: $tool is pinned to $pin in .prototools, but PATH holds only:" >&2
    printf '%s\n' "$1" >&2
    echo "pinned: \`proto install $tool\` provides the pin; nothing has to be uninstalled." >&2
    exit 1
}

seen=
set -f
IFS=:
for dir in $PATH; do
    [ -f "$dir/$tool" ] && [ -x "$dir/$tool" ] || continue
    case $seen in *"($dir/$tool)"*) continue ;; esac
    found=$(version_of "$dir/$tool") || found=
    if [ "$found" = "$pin" ]; then
        unset IFS
        set +f
        PATH="$dir:$PATH" exec "$@"
    fi
    seen="$seen  $tool ${found:-of unknown version} ($dir/$tool)
"
done
stop "${seen:-  no $tool on PATH}"

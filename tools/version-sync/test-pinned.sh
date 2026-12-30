#!/bin/sh
# Runs pinned.sh against stand-in tools and a stand-in .prototools.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
failed=0

mkdir -p "$tmp/tree/tools/version-sync"
cp "$here/pinned.sh" "$tmp/tree/tools/version-sync/"
printf 'deno = "2.1.4"\n' >"$tmp/tree/.prototools"

# fake <dir> <program> <what --version prints>
fake() {
    mkdir -p "$tmp/$1"
    printf '#!/bin/sh\necho "%s"\n' "$3" >"$tmp/$1/$2"
    chmod +x "$tmp/$1/$2"
}
fake new deno 'deno 2.7.1 (stable, release, x)'
fake 'pin ned' deno 'deno 2.1.4 (stable, release, x)'
fake near deno 'deno 2.1.40 (stable, release, x)'

# expect <name> <exit status> <pattern in the output> <dirs before the system's> <args...>
expect() {
    name=$1 want=$2 pattern=$3 dirs=$4
    shift 4
    status=0
    out=$(PATH="$dirs:/usr/bin:/bin" /bin/sh "$tmp/tree/tools/version-sync/pinned.sh" "$@" 2>&1) || status=$?
    if [ "$status" -eq "$want" ] && printf '%s\n' "$out" | grep -- "$pattern" >/dev/null; then
        echo "ok    $name"
    else
        printf 'FAIL  %s: exit %s\n%s\n' "$name" "$status" "$out" >&2
        failed=1
    fi
}

both="$tmp/new:$tmp/pin ned"
expect 'the pinned deno runs though another comes first' 0 '^deno 2.1.4 ' "$both" deno deno --version
expect 'a script finds the pinned deno too' 0 '^deno 2.1.4 ' "$both" deno sh -c 'deno --version'
expect 'arguments arrive whole' 0 '^<a b><\*>$' "$both" deno printf '<%s>' 'a b' '*'
expect 'the exit status of the command is kept' 7 '' "$both" deno sh -c 'exit 7'
expect 'without the pin the version found is named' 1 'deno 2.7.1 (.*/new/deno)' "$tmp/new" deno deno --version
expect 'without the pin the pin is named' 1 'pinned to 2.1.4' "$tmp/new" deno deno --version
expect 'a longer version is not the pin' 1 'deno 2.1.40 ' "$tmp/near" deno deno --version
expect 'no deno at all stops' 1 'no deno on PATH' "$tmp/none" deno deno --version
expect 'a tool without a pin stops' 2 'no pin for zig' "$both" zig true
expect 'no command stops' 2 'usage: ' "$both" deno

[ "$failed" -eq 0 ] || exit 1
echo 'test-pinned: all passed.'

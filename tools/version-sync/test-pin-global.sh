#!/bin/sh
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
scratch="$PWD/.test-pin-global-$$"
mkdir "$scratch"
trap 'rm -rf "$scratch"' EXIT HUP INT TERM
mkdir -p "$scratch/bin" "$scratch/checkout/.git" "$scratch/checkout/plugins" \
    "$scratch/source root/plugins" "$scratch/run"

cat >"$scratch/bin/git" <<'EOF'
#!/bin/sh
[ "$*" = 'rev-parse --path-format=absolute --git-common-dir' ] || exit 1
[ "${FORBID_GIT:-0}" = 0 ] || exit 1
printf '%s\n' "$FAKE_COMMON_DIR"
EOF
cat >"$scratch/bin/proto" <<'EOF'
#!/bin/sh
printf '<%s>' "$@" >>"$PROTO_LOG"
printf '\n' >>"$PROTO_LOG"
EOF
chmod +x "$scratch/bin/git" "$scratch/bin/proto"
PATH="$scratch/bin:/usr/bin:/bin"
FAKE_COMMON_DIR="$scratch/checkout/.git"
PROTO_LOG="$scratch/calls"
export PATH FAKE_COMMON_DIR PROTO_LOG

cat >"$scratch/run/.prototools" <<'EOF'
kubectl = "1.2.3"
talosctl = "4.5.6"
[tools.kubectl]
plugin = "file://./plugins/kube.wasm"
[tools.talosctl]
plugin = "file://./plugins/talos.wasm"
EOF
cat >"$scratch/source root/.prototools" <<'EOF'
kubectl = "7.8.9"
talosctl = "10.11.12"
[tools.kubectl]
plugin = "file://./plugins/kube.wasm"
[tools.talosctl]
plugin = "file://./plugins/talos.wasm"
EOF
for root in "$scratch/checkout" "$scratch/source root"; do
    : >"$root/plugins/kube.wasm"
    : >"$root/plugins/talos.wasm"
done

expected() {
    root=$1 kube=$2 talos=$3
    cat <<EOF
<plugin><add><--to><global><kubectl><file://$root/plugins/kube.wasm>
<pin><--to><global><kubectl><$kube>
<install><kubectl><$kube>
<plugin><add><--to><global><talosctl><file://$root/plugins/talos.wasm>
<pin><--to><global><talosctl><$talos>
<install><talosctl><$talos>
EOF
}

cd "$scratch/run"
: >"$PROTO_LOG"
(unset VERSION_SYNC_PIN_ROOT; sh "$here/pin-global.sh")
expected "$scratch/checkout" 1.2.3 4.5.6 >"$scratch/expected"
cmp "$scratch/expected" "$PROTO_LOG"
echo 'ok    default pins from cwd and plugins from checkout'

: >"$PROTO_LOG"
FORBID_GIT=1 VERSION_SYNC_PIN_ROOT='../source root' sh "$here/pin-global.sh"
expected "$scratch/source root" 7.8.9 10.11.12 >"$scratch/expected"
cmp "$scratch/expected" "$PROTO_LOG"
echo 'ok    explicit source wins over a different checkout'

: >"$PROTO_LOG"
mv .prototools "$scratch/default-pins"
FORBID_GIT=1 VERSION_SYNC_PIN_ROOT='../source root' sh "$here/pin-global.sh"
mv "$scratch/default-pins" .prototools
expected "$scratch/source root" 7.8.9 10.11.12 >"$scratch/expected"
cmp "$scratch/expected" "$PROTO_LOG"
echo 'ok    explicit relative root supplies pins and plugins'

expect_failure() {
    name=$1 pattern=$2
    shift 2
    : >"$PROTO_LOG"
    status=0
    out=$("$@" 2>&1) || status=$?
    if [ "$status" -eq 0 ] || ! printf '%s\n' "$out" | grep -F "$pattern" >/dev/null || [ -s "$PROTO_LOG" ]; then
        printf 'FAIL  %s: exit %s\n%s\n' "$name" "$status" "$out" >&2
        exit 1
    fi
    echo "ok    $name"
}

mkdir "$scratch/empty"
expect_failure 'missing source .prototools' 'no .prototools' \
    env VERSION_SYNC_PIN_ROOT="$scratch/empty" sh "$here/pin-global.sh"
expect_failure 'missing source directory' 'source root' \
    env VERSION_SYNC_PIN_ROOT="$scratch/no source root" sh "$here/pin-global.sh"
printf 'talosctl = "1.0"\n' >"$scratch/empty/.prototools"
expect_failure 'missing pin' 'no pin or plugin for kubectl' \
    env VERSION_SYNC_PIN_ROOT="$scratch/empty" sh "$here/pin-global.sh"
cp "$scratch/source root/.prototools" "$scratch/empty/.prototools"
expect_failure 'missing plugin file' 'no pin or plugin for kubectl' \
    env VERSION_SYNC_PIN_ROOT="$scratch/empty" sh "$here/pin-global.sh"
mkdir "$scratch/empty/plugins"
: >"$scratch/empty/plugins/kube.wasm"
: >"$PROTO_LOG"
status=0
out=$(VERSION_SYNC_PIN_ROOT="$scratch/empty" sh "$here/pin-global.sh" 2>&1) || status=$?
if [ "$status" -eq 0 ] || ! printf '%s\n' "$out" | grep -F 'no pin or plugin for talosctl' >/dev/null; then
    printf 'FAIL  missing second plugin: exit %s\n%s\n' "$status" "$out" >&2
    exit 1
fi
expected "$scratch/empty" 7.8.9 10.11.12 | head -3 >"$scratch/expected"
cmp "$scratch/expected" "$PROTO_LOG"
echo 'ok    missing second plugin stops after first tool'
printf 'kubectl = "1.0"\n[tools.kubectl]\nplugin = "file://./"\n' >"$scratch/empty/.prototools"
expect_failure 'empty plugin path' 'no pin or plugin for kubectl' \
    env VERSION_SYNC_PIN_ROOT="$scratch/empty" sh "$here/pin-global.sh"
printf 'kubectl = "1.0"\n[tools.kubectl]\nplugin = "not-a-file"\n' >"$scratch/empty/.prototools"
expect_failure 'invalid plugin URL' 'no pin or plugin for kubectl' \
    env VERSION_SYNC_PIN_ROOT="$scratch/empty" sh "$here/pin-global.sh"
printf 'node = "1.0"\n' >.prototools
expect_failure 'default missing pins stops' 'no pin or plugin for kubectl' \
    sh -c 'unset VERSION_SYNC_PIN_ROOT; exec sh "$1"' sh "$here/pin-global.sh"
rm .prototools
expect_failure 'default missing .prototools stops' 'no .prototools' \
    sh -c 'unset VERSION_SYNC_PIN_ROOT; exec sh "$1"' sh "$here/pin-global.sh"

echo 'test-pin-global: all passed.'

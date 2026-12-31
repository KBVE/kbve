#!/bin/sh
# Runs check-drift.sh on a copy of the files it reads, with the rust and
# buildkit pins agreeing and then broken one way at a time. A file this
# repository does not have gets a stand-in that agrees with the pins, so the
# claims it carries are exercised whether or not the real file is in the tree.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

daemon=kube/buildkit/manifests/buildkitd.yaml
client=docker/runner/Dockerfile
deno_ci=services/functions/deno/ci.yml
tag='moby/buildkit:v[0-9.]*'
bumped='moby/buildkit:v99.0.0'
failed=0

stand_in() {
    case $1 in
    "$daemon")
        cat <<'EOF'
spec:
    containers:
        - name: buildkitd
          image: moby/buildkit:v0.23.2
        - name: cache-watchdog
          image: moby/buildkit:v0.23.2
EOF
        ;;
    "$client")
        cat <<'EOF'
ARG BUILDKIT_VERSION=0.23.2
EOF
        ;;
    "$deno_ci")
        printf 'image: denoland/deno:alpine-%s\n' "$(sed -n 's/^deno = "\(.*\)".*/\1/p' "$root/.prototools" | head -1)"
        ;;
    esac
}

copy_tree() {
    rm -rf "$tmp/tree"
    for f in .prototools .moon/toolchains.yml package.json rust-toolchain.toml \
        uv.toml services/kubectl/Dockerfile docker/base/Dockerfile \
        "$deno_ci" "$daemon" "$client" tools/version-sync/check-drift.sh; do
        mkdir -p "$tmp/tree/$(dirname "$f")"
        if [ "$f" = "$daemon" ] || [ "$f" = "$client" ]; then
            stand_in "$f" >"$tmp/tree/$f"
        elif [ -f "$root/$f" ]; then
            cp "$root/$f" "$tmp/tree/$f"
        else
            stand_in "$f" >"$tmp/tree/$f"
        fi
    done
}

# edit <file> <sed expression>
edit() {
    sed "$2" "$tmp/tree/$1" >"$tmp/edited"
    if cmp -s "$tmp/edited" "$tmp/tree/$1"; then
        echo "FAIL  the edit changed nothing in $1: $2" >&2
        failed=1
    fi
    cp "$tmp/edited" "$tmp/tree/$1"
}

# expect <name> <exit status> <pattern a line of the output must match>
expect() {
    status=0
    out=$(sh "$tmp/tree/tools/version-sync/check-drift.sh" 2>&1) || status=$?
    if [ "$status" -eq "$2" ] && printf '%s\n' "$out" | grep -q "$3"; then
        echo "ok    $1"
    else
        printf 'FAIL  %s: exit %s\n%s\n' "$1" "$status" "$out" >&2
        failed=1
    fi
}

copy_tree
expect 'matching BuildKit pins agree' 0 '^ok    buildkit '

copy_tree
cp "$root/$client" "$tmp/tree/$client"
client_version=$(sed -n 's/^ARG BUILDKIT_VERSION=\([0-9.]*\)$/\1/p' "$root/$client")
sed "s#0.23.2#$client_version#g" "$tmp/tree/$daemon" >"$tmp/edited"
cp "$tmp/edited" "$tmp/tree/$daemon"
expect 'the runner Dockerfile pin is recognized' 0 '^ok    buildkit '

copy_tree
edit "$daemon" "s#$tag#$bumped#"
expect 'a daemon bump alone is drift' 1 '^DRIFT buildkit buildkitd.yaml=99.0.0 != '

copy_tree
edit "$client" 's/^ARG BUILDKIT_VERSION=.*/ARG BUILDKIT_VERSION=99.0.0/'
expect 'a client bump alone is drift' 1 '^DRIFT buildkit .*docker/runner/Dockerfile=99.0.0$'

copy_tree
edit "$daemon" "/name: cache-watchdog/,\$s#$tag#$bumped#"
expect 'a daemon manifest moved by half is drift' 1 '^DRIFT buildkit '

copy_tree
edit "$client" 's/^ARG BUILDKIT_VERSION=/# ARG BUILDKIT_VERSION=/'
expect 'a client pin left only in a comment is missing' 1 '^SKIP  buildkit '

copy_tree
edit "$client" 's/^ARG BUILDKIT_VERSION=.*/ARG BUILDKIT_VERSION=invalid/'
expect 'a malformed client pin is missing' 1 '^SKIP  buildkit '

copy_tree
printf 'ARG BUILDKIT_VERSION=99.0.0\n' >>"$tmp/tree/$client"
expect 'conflicting client pins are drift' 1 '^DRIFT buildkit '

copy_tree
edit "$daemon" "s#$tag#&-rootless#"
expect 'an image variant of the same version agrees' 0 '^ok    buildkit '

copy_tree
edit .prototools 's/^rust = .*/rust = "99.0.0"/'
edit .moon/toolchains.yml "s/$(sed -n 's/^rust = "\(.*\)"/\1/p' "$root/.prototools")/99.0.0/"
edit rust-toolchain.toml 's/^channel = .*/channel = "99.0.0"/'
expect 'a rust pin that leaves the base image behind is drift' 1 \
    '^DRIFT rust  *.prototools=99.0.0 != docker/base/Dockerfile='

copy_tree
edit docker/base/Dockerfile 's/^ENV RUST_VERSION=.*/ENV RUST_VERSION=99.0.0/'
expect 'a base image that moves alone is drift' 1 \
    '^DRIFT rust  *.*docker/base/Dockerfile=99.0.0$'

copy_tree
edit docker/base/Dockerfile 's/^ENV RUST_VERSION=.*/ENV RUST_VERSION/'
expect 'a base image that names no rust is missing' 1 '^SKIP  rust  *'

copy_tree
rm "$tmp/tree/$daemon"
expect 'a pin whose other file is not in the tree is named, not failed' 0 '^n/a   buildkit '

copy_tree
rm "$tmp/tree/$client"
expect 'a missing client file is named, not failed' 0 '^n/a   buildkit '

copy_tree
sed '/^kubectl = /d' "$tmp/tree/.prototools" >"$tmp/edited"
cp "$tmp/edited" "$tmp/tree/.prototools"
expect 'no kubectl pin is no kubectl claim' 0 '^n/a   kubectl '

copy_tree
printf 'kubectl = "%s"\n' "$(sed -n 's/^ARG KUBECTL_VERSION=\(.*\)/\1/p' "$tmp/tree/services/kubectl/Dockerfile")" \
    >>"$tmp/tree/.prototools"
expect 'a kubectl pin the Dockerfile follows agrees' 0 '^ok    kubectl '

copy_tree
printf 'kubectl = "99.0.0"\n' >>"$tmp/tree/.prototools"
expect 'a kubectl pin the Dockerfile does not follow is drift' 1 '^DRIFT kubectl '

[ "$failed" -eq 0 ] || exit 1
echo 'test-check-drift: all passed.'

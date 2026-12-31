#!/bin/sh
# Checks that the toolchain versions claimed in more than one file agree.
#
# .prototools is what proto provisions from. The others are second claims, read
# by tools that run when moon is not the entrypoint: package.json by corepack,
# rust-toolchain.toml by bare cargo, uv.toml by uv, .moon/toolchains.yml by
# moon itself. A version that drifts between a pair is one some entrypoint runs
# that proto never pinned -- green locally, wrong in the pipeline that used the
# other file. This is the guard the .prototools header points at.
#
# Exits non-zero and names every mismatch; prints the agreed version otherwise.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$root"

fail=0

# The pin for a tool in .prototools, e.g. `rust = "1.101.0"`.
proto_pin() { sed -n "s/^$1 = \"\\([^\"]*\\)\".*/\\1/p" .prototools | head -1; }

# Every distinct buildkit version a file runs, so one that moves only some of
# its pins matches nothing.
buildkit_pins() {
    sed -n 's|^[^#]*moby/buildkit:v\([0-9.]*\).*|\1|p' "$1" | sort -u | xargs
}

buildkit_client_pin() {
    sed -n 's/^ARG BUILDKIT_VERSION=\([0-9][0-9.]*\)[[:space:]]*$/\1/p' "$1" | sort -u | xargs
}

# The `version:` under a top-level key in .moon/toolchains.yml.
toolchain_pin() {
    awk -v k="$1:" '
        $0 == k { ink = 1; next }
        ink && /^[[:space:]]*version:/ {
            gsub(/[^0-9A-Za-z.\-]/, "", $2); print $2; exit
        }
        ink && /^[a-zA-Z]/ { ink = 0 }
    ' .moon/toolchains.yml
}

check() {
    name=$1; a=$2; alabel=$3; b=$4; blabel=$5
    if [ -z "$a" ] || [ -z "$b" ]; then
        printf 'SKIP  %-5s %s or %s not found\n' "$name" "$alabel" "$blabel" >&2
        fail=1
    elif [ "$a" != "$b" ]; then
        printf 'DRIFT %-5s %s=%s != %s=%s\n' "$name" "$alabel" "$a" "$blabel" "$b" >&2
        fail=1
    else
        printf 'ok    %-5s %s (%s, %s)\n' "$name" "$a" "$alabel" "$blabel"
    fi
}

pnpm_pkg=$(sed -n 's/.*"packageManager": *"pnpm@\([^"]*\)".*/\1/p' package.json | head -1)
rust_rt=$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' rust-toolchain.toml | head -1)
rust_base=$(sed -n 's/^ENV RUST_VERSION=\([0-9.]*\).*/\1/p' docker/base/Dockerfile | head -1)
uv_cfg=$(sed -n 's/^required-version *= *"==*\([0-9.]*\)".*/\1/p' uv.toml | head -1)
deno_ci=$(sed -n 's#.*denoland/deno:alpine-\([0-9.]*\).*#\1#p' services/functions/deno/ci.yml 2>/dev/null | head -1)
kubectl_img=$(sed -n 's/^ARG KUBECTL_VERSION=\([0-9.]*\).*/\1/p' services/kubectl/Dockerfile 2>/dev/null | head -1)

# This repository holds a subset of the tree these pins were first written for:
# no kube/, no .gitlab/, and .prototools does not pin the cluster's own tools. A
# claim whose other half is not here is named and left out rather than failed. A
# claim whose files are here but cannot be read still fails, above.
absent() { printf 'n/a   %-5s %s\n' "$1" "$2"; }

# .prototools <-> .moon/toolchains.yml (every version toolchains.yml also claims)
check node "$(proto_pin node)" .prototools "$(toolchain_pin node)" toolchains.yml
check pnpm "$(proto_pin pnpm)" .prototools "$(toolchain_pin pnpm)" toolchains.yml
check deno "$(proto_pin deno)" .prototools "$(toolchain_pin deno)" toolchains.yml
check rust "$(proto_pin rust)" .prototools "$(toolchain_pin rust)" toolchains.yml

# .prototools <-> the single-tool files outside moon
check pnpm "$(proto_pin pnpm)" .prototools "$pnpm_pkg" package.json
check rust "$(proto_pin rust)" .prototools "$rust_rt" rust-toolchain.toml
check uv   "$(proto_pin uv)"   .prototools "$uv_cfg"  uv.toml

# .prototools <-> the image edge-test runs in
if [ -f services/functions/deno/ci.yml ]; then
    check deno "$(proto_pin deno)" .prototools "$deno_ci" services/functions/deno/ci.yml
else
    absent deno 'services/functions/deno/ci.yml is not in this tree'
fi

# .prototools <-> the compiler every CI cargo job starts with
check rust "$(proto_pin rust)" .prototools "$rust_base" docker/base/Dockerfile

# .prototools <-> the image the cluster's own jobs run kubectl from
if [ -n "$(proto_pin kubectl)" ]; then
    check kubectl "$(proto_pin kubectl)" .prototools "$kubectl_img" services/kubectl/Dockerfile
else
    absent kubectl '.prototools pins no kubectl'
fi

# the cluster's buildkitd <-> the buildctl every image job runs
if [ -f kube/buildkit/manifests/buildkitd.yaml ] && [ -f docker/runner/Dockerfile ]; then
    check buildkit "$(buildkit_pins kube/buildkit/manifests/buildkitd.yaml)" buildkitd.yaml \
        "$(buildkit_client_pin docker/runner/Dockerfile)" docker/runner/Dockerfile
else
    absent buildkit 'kube/buildkit/manifests/buildkitd.yaml or docker/runner/Dockerfile is not in this tree'
fi

[ "$fail" -eq 0 ] || { echo "check-drift: pins disagree -- see above." >&2; exit 1; }
echo "check-drift: all dual-claimed pins agree."

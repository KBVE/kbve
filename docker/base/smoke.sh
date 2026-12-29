#!/bin/sh
# usage: smoke.sh BUILDER RUNTIME. The tools are there, and what the builder
# compiles runs on the runtime.
set -eu
docker run --rm "$1" sh -euc '
    [ "$(rustc --version | cut -d" " -f2)" = "$RUST_VERSION" ]
    cargo clippy --version
    cargo fmt --version
    cargo chef --version
    sccache --version
    mold --version
    protoc --version
    node --version
    pnpm --version'
work=$(mktemp -d)
docker run --rm "$1" sh -euc '
    echo "fn main() { println!(\"{}\", std::env::consts::ARCH); }" > /tmp/hello.rs
    RUSTC_WRAPPER= rustc -O -C link-arg=-Wl,--no-as-needed -C link-arg=-lpq -o /tmp/hello /tmp/hello.rs
    cat /tmp/hello' > "$work/hello"
chmod 755 "$work" "$work/hello"
# libpq is linked too, so this fails if the runtime cannot load it or jemalloc.
out=$(docker run --rm -v "$work/hello:/hello:ro" --entrypoint /hello "$2" 2>&1)
echo "runtime ran: $out"
[ "$(printf '%s\n' "$out" | wc -l)" -eq 1 ]
if docker run --rm --entrypoint sh "$2" -c true 2>/dev/null; then
    echo "the runtime has a shell"
    exit 1
fi
rm -rf "$work"

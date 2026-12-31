#!/bin/sh
# Builds psx-client to wasm and writes the bindings into src/online/wasm,
# which is gitignored. Run from the workspace root.
set -eu
PATH="$HOME/.cargo/bin:$PATH"
cargo build --release -p psx-client --target wasm32-unknown-unknown
target=$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
wasm-bindgen --target web --out-dir apps/chuckrpg/game/src/online/wasm \
    "$target/wasm32-unknown-unknown/release/psx_client.wasm"

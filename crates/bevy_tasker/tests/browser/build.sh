#!/bin/sh
set -eu
cd "$(dirname "$0")"
toolchain=nightly-2026-10-01
# Cargo can otherwise find a stable rustc first on PATH and use its sysroot.
RUSTC=$(rustup which --toolchain "$toolchain" rustc)
export RUSTC
target=wasm32-unknown-unknown
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$(pwd)/target}"
unset CARGO_ENCODED_RUSTFLAGS
export RUSTFLAGS="-C target-feature=+atomics,+bulk-memory,+mutable-globals,+reference-types,+simd128 -C llvm-args=--wasm-enable-sjlj -C link-arg=--import-memory -C link-arg=--shared-memory -C link-arg=--max-memory=4294967296 -C link-arg=--export=__heap_base -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base"
rustup run "$toolchain" cargo build --locked -p bevy_tasker --example threaded --target "$target" -Z build-std=std,panic_abort
wasm-bindgen "$CARGO_TARGET_DIR/$target/debug/examples/threaded.wasm" --target web --out-dir "$CARGO_TARGET_DIR/tasker-smoke"
cp index.html worker.js "$CARGO_TARGET_DIR/tasker-smoke/"
echo "Serve $CARGO_TARGET_DIR/tasker-smoke on localhost with COOP same-origin and COEP require-corp."

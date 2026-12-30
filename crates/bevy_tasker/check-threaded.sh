#!/bin/sh
# Install once with rustup toolchain install nightly-2026-10-01 --profile minimal --component rust-src
set -eu
cd "$(dirname "$0")"
toolchain=nightly-2026-10-01
# Cargo can otherwise find a stable rustc first on PATH and use its sysroot.
RUSTC=$(rustup which --toolchain "$toolchain" rustc)
export RUSTC
target=wasm32-unknown-unknown
features=+atomics,+bulk-memory,+mutable-globals
unset CARGO_ENCODED_RUSTFLAGS
export RUSTFLAGS="-C target-feature=$features"
# A successful default wasm check skips the worker queue entirely.
if ! "$RUSTC" --target "$target" -C "target-feature=$features" --print cfg | grep -qx 'target_feature="atomics"'; then
    echo "Threaded wasm requires the atomics cfg and $toolchain with rust-src." >&2
    exit 1
fi
rustup run "$toolchain" cargo check --locked -p bevy_tasker --target "$target" -Z build-std=std,panic_abort

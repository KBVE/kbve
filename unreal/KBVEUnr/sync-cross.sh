#!/bin/sh
# Builds crates/unr for the platforms this machine is not, into ThirdParty/unr.
# Only the staticlib: the crate's cdylib would need each platform's linker.
set -eu
cd "$(dirname "$0")/../.."
dest=unreal/KBVEUnr/ThirdParty/unr

sync() {
	cargo rustc --locked -p unr --release --lib --crate-type staticlib --target "$1"
	mkdir -p "$dest/lib/$2"
	cp "${CARGO_TARGET_DIR:-dist/target}/$1/release/$3" "$dest/lib/$2/$3"
}

sync x86_64-pc-windows-msvc Win64 unr.lib
sync x86_64-unknown-linux-gnu Linux libunr.a

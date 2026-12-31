#!/bin/sh
# The Rust library for this machine, into app/bin.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
# As fast as release, without the whole-program link that takes minutes a change.
(cd "$root" && cargo build --profile soak -p geoatlas-gdext)
case $(uname -s) in
Darwin) to=macos lib=libgeoatlas.dylib ;;
Linux) to=linux lib=libgeoatlas.so ;;
*) echo "no desktop build for $(uname -s) yet" >&2; exit 1 ;;
esac
mkdir -p "$here/app/bin/$to"
# Moved into place: macOS kills an open editor whose library is written over.
cp "${CARGO_TARGET_DIR:-$root/target}/soak/$lib" "$here/app/bin/$to/$lib.new"
mv "$here/app/bin/$to/$lib.new" "$here/app/bin/$to/$lib"

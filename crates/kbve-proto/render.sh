#!/bin/sh
# .gen from schemas/proto, run from the workspace root; settle.sh then moves it
# into src/gen. buf's remote plugins write the tonic services and the mod.rs
# tree; the message code comes from tools/protoc-gen-prost over a buf image,
# because buf's remote prost plugin refuses options past 8192 bytes and
# prost.opts is past that.
set -eu

buf=node_modules/.bin/buf
image=$(mktemp -d)/kbve.binpb
trap 'rm -rf "$(dirname "$image")"' EXIT

"$buf" generate schemas/proto \
    --template crates/kbve-proto/buf.gen.yaml \
    --clean \
    --exclude-path schemas/proto/meme \
    --exclude-path schemas/proto/kbve/common.proto
"$buf" build schemas/proto \
    --exclude-path schemas/proto/meme \
    --exclude-path schemas/proto/kbve/common.proto \
    -o "$image"
cargo run --quiet --locked -p kbve-protoc-gen-prost -- \
    "$image" crates/kbve-proto/prost.opts crates/kbve-proto/.gen

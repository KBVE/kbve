# ChuckRPG: the game's page and the zone that holds its shared valley, in one image,
# as either is of use only with the other's valley. Built from the workspace root.

# The root manifest is cut down to the crates the zone needs, since cargo will
# not load a workspace with members missing.
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder
ENV CARGO_INCREMENTAL=0

COPY Cargo.toml Cargo.lock ./
COPY crates/kbve-proto crates/kbve-proto
COPY crates/jedi crates/jedi
COPY crates/simbody3d crates/simbody3d
COPY apps/chuckrpg/game/sim apps/chuckrpg/game/sim
COPY apps/chuckrpg/game/client apps/chuckrpg/game/client
COPY apps/chuckrpg/game/zone apps/chuckrpg/game/zone

RUN awk 'BEGIN { skip = 0 } \
    /^members = \[/ { print "members = [\"crates/kbve-proto\", \"crates/jedi\", \"crates/simbody3d\", \"apps/chuckrpg/game/sim\", \"apps/chuckrpg/game/client\", \"apps/chuckrpg/game/zone\"]"; skip = 1; next } \
    skip && /^\]/ { skip = 0; next } \
    !skip { print }' Cargo.toml > Cargo.cut && mv Cargo.cut Cargo.toml

# `RUSTC_WRAPPER=` on the install only: see apps/rareicon/web/server/Dockerfile.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=psx-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=psx-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=psx-sccache \
    rustup target add wasm32-unknown-unknown && \
    RUSTC_WRAPPER= cargo install wasm-bindgen-cli \
        --version "$(sed -n "s/^wasm-bindgen = .*version = .=\([0-9.]*\).*/\1/p" Cargo.toml)" \
        --locked && \
    cargo build --release -p psx-zone && \
    strip target/release/psx-zone && \
    sh apps/chuckrpg/game/client/wasm.sh

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS page

WORKDIR /app

COPY . .
COPY --from=builder /app/apps/chuckrpg/game/src/online/wasm apps/chuckrpg/game/src/online/wasm

RUN sh apps/chuckrpg/game/models.sh check

# Where the page finds its zone. It is given the player's token, so it is told here and nowhere else.
ENV VITE_PSX_ZONE=wss://chuckrpg.com/play/ws

RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    pnpm install --frozen-lockfile --filter @kbve/chuckrpg-game... && \
    cd apps/chuckrpg/game && ../../../node_modules/.bin/vite build && \
    find dist -type f \( -name "*.js" -o -name "*.css" -o -name "*.html" -o -name "*.json" -o -name "*.wasm" -o -name "*.glb" -o -name "*.bin" -o -name "*.txt" \) -print0 | \
    xargs -0 -P "$(nproc)" -n 1 sh -c 'gzip -9 -f -k "$1" && brotli -q 9 -f --keep "$1"' _

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/target/release/psx-zone /app/psx-zone
COPY --from=page --chown=10001:10001 /app/apps/chuckrpg/game/dist /app/dist/play

ENV ZONE_ADDR=0.0.0.0:7211 \
    STATIC_DIR=/app/dist \
    RUST_LOG=info

EXPOSE 7211

ENTRYPOINT ["/app/psx-zone"]

# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# discordsh-bot
#
# Built FROM the workspace's own base images, so everything the toolchain
# needs -- rust, cargo-chef, sccache, mold, protoc, make, the jemalloc and
# libpq headers -- is already in the builder, and the runtime already carries
# jemalloc on LD_PRELOAD, libpq, CA certs and the non-root 10001 user.
#
# Context is the workspace root, not this directory: cargo has to load the
# whole workspace to build one member of it.
# ============================================================================

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# Cargo loads every member's manifest, so the image needs the whole tree.
COPY . .
ENV CARGO_TARGET_DIR=/app/target

# target/ is a cache mount rather than a layer: it is the expensive thing to
# rebuild and the useless thing to ship. Anything wanted from it has to be
# copied out before the stage ends, because a cache mount is not committed.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=discordsh-bot-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=discordsh-bot-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=discordsh-bot-sccache \
    --mount=type=cache,target=/app/target,id=discordsh-bot-target \
    cargo build --release -p discordsh-bot --features jemalloc && \
    strip target/release/discordsh-bot && \
    cp target/release/discordsh-bot /app/discordsh-bot

# ============================================================================
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/discordsh-bot /app/discordsh-bot

# Fonts for the game cards, which resvg rasterises at runtime. The only files
# the binary needs beside itself: templates/ is askama, compiled in, and
# data/mapdb.json has no runtime reader.
COPY --chown=10001:10001 apps/discordsh/bot/alagard.ttf /app/alagard.ttf
COPY --chown=10001:10001 apps/discordsh/bot/NotoSansSymbols-Regular.ttf /app/NotoSansSymbols-Regular.ttf

ENV RUST_LOG=discordsh_bot=debug,kbve=debug \
    FONT_PATH=/app/alagard.ttf \
    SYMBOL_FONT_PATH=/app/NotoSansSymbols-Regular.ttf \
    HEALTH_PORT=4322

EXPOSE 4322

ENTRYPOINT ["/app/discordsh-bot"]

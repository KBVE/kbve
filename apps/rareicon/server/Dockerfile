# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# rareicon-server
#
# Built FROM the workspace's own base images, so the toolchain -- rust,
# cargo-chef, sccache, mold, protoc -- is already in the builder, and the
# runtime already carries CA certs and the non-root 10001 user the Fleet's
# securityContext expects.
#
# Context is the workspace root, not this directory: cargo has to load the whole
# workspace to build one member of it.
#
# No assets. The client owns the tilesheets and the rigs; this process owns
# where everybody is, and ships as one static-ish binary and nothing else.
# ============================================================================

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app
# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

# `--features agones,supabase` is the whole difference between this image and a
# local build. The SDK talks to a sidecar that only exists in a pod, and the
# sign-in verifier wants a Supabase project to fetch keys from, so both are off
# by default and turned on exactly here -- see apps/rareicon/server/README.md.
#
# target/ is a cache mount rather than a layer: it is the expensive thing to
# rebuild and the useless thing to ship, so the binary is copied out before the
# stage ends.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=rareicon-server-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=rareicon-server-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=rareicon-server-sccache \
    --mount=type=cache,target=/app/target,id=rareicon-server-target \
    cargo build --release -p rareicon-server --features agones,supabase && \
    strip target/release/rareicon-server && \
    cp target/release/rareicon-server /app/rareicon-server

# ============================================================================
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/rareicon-server /app/rareicon-server

# Ports, and only ports. Everything else -- the signing key, the public
# addresses, how loud to be -- is the Fleet's to set, because it differs between
# one deployment and the next and a default baked in here would be a default
# nobody can see.
ENV RAREICON_UDP_PORT=7985 \
    RAREICON_WS_PORT=7986 \
    RAREICON_HTTP_PORT=7987 \
    RUST_LOG=info,rareicon_server=debug

EXPOSE 7985/udp 7986 7987

ENTRYPOINT ["/app/rareicon-server"]

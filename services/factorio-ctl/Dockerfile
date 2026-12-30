# check=skip=FromPlatformFlagConstDisallowed
# factorio-ctl: REST API for the Agones-managed Factorio server.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=factorio-ctl-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=factorio-ctl-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=factorio-ctl-sccache \
    --mount=type=cache,target=/app/target,id=factorio-ctl-target \
    cargo build --release -p factorio-ctl && \
    strip target/release/factorio-ctl && \
    cp target/release/factorio-ctl /app/factorio-ctl

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/factorio-ctl /app/factorio-ctl

ENV HTTP_HOST=0.0.0.0 \
    FACTORIO_CTL_PORT=9002 \
    RUST_LOG=factorio_ctl=info,tower_http=info

EXPOSE 9002

ENTRYPOINT ["/app/factorio-ctl"]

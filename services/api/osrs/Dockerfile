# check=skip=FromPlatformFlagConstDisallowed
# kbve-osrs: /api/v1/osrs for kbve.com. Context is the workspace root, because
# cargo loads every member's manifest to build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app
# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-osrs-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-osrs-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-osrs-sccache \
    --mount=type=cache,target=/app/target,id=kbve-osrs-target \
    cargo build --release -p kbve-osrs && \
    strip target/release/kbve-osrs && \
    cp target/release/kbve-osrs /app/kbve-osrs

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-osrs /app/kbve-osrs

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    RUST_LOG=info

EXPOSE 8080

ENTRYPOINT ["/app/kbve-osrs"]

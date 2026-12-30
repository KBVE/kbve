# check=skip=FromPlatformFlagConstDisallowed
# kbve-cdn: cdn.kbve.com and kbve.com/_kbve.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-cdn-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-cdn-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-cdn-sccache \
    --mount=type=cache,target=/app/target,id=kbve-cdn-target \
    cargo build --release -p kbve-cdn && \
    strip target/release/kbve-cdn && \
    cp target/release/kbve-cdn /app/kbve-cdn

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-cdn /app/kbve-cdn
COPY --chown=10001:10001 services/cdn/assets /app/assets

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    CDN_DATA=/data \
    CDN_ASSETS=/app/assets \
    RUST_LOG=kbve_cdn=info,tower_http=warn

EXPOSE 8080

ENTRYPOINT ["/app/kbve-cdn"]

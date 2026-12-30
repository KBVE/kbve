# check=skip=FromPlatformFlagConstDisallowed
# dashboard-proxy: kbve.com's /dashboard/<svc>/proxy routes.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=dashboard-proxy-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=dashboard-proxy-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=dashboard-proxy-sccache \
    --mount=type=cache,target=/app/target,id=dashboard-proxy-target \
    cargo build --release -p dashboard-proxy && \
    strip target/release/dashboard-proxy && \
    cp target/release/dashboard-proxy /app/dashboard-proxy

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/dashboard-proxy /app/dashboard-proxy

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    RUST_LOG=info

EXPOSE 8080

ENTRYPOINT ["/app/dashboard-proxy"]

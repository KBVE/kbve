# check=skip=FromPlatformFlagConstDisallowed
# kbve-bbs: the telnet board and its claim API for kbve.com.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-bbs-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-bbs-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-bbs-sccache \
    --mount=type=cache,target=/app/dist/target,id=kbve-bbs-target \
    cargo build --release -p kbve-bbs && \
    strip dist/target/release/kbve-bbs && \
    cp dist/target/release/kbve-bbs /app/kbve-bbs

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-bbs /app/kbve-bbs

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    RUST_LOG=info

EXPOSE 8080 6400 6401 2222

ENTRYPOINT ["/app/kbve-bbs"]

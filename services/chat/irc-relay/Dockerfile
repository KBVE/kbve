# check=skip=FromPlatformFlagConstDisallowed
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app
# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=irc-relay-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=irc-relay-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=irc-relay-sccache \
    --mount=type=cache,target=/app/target,id=irc-relay-target \
    cargo build --release -p irc-relay && \
    strip target/release/irc-relay && \
    cp target/release/irc-relay /app/irc-relay

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/irc-relay /app/irc-relay

ENV RUST_LOG=info

ENTRYPOINT ["/app/irc-relay"]

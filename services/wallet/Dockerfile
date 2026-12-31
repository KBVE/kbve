# check=skip=FromPlatformFlagConstDisallowed
# kbve-wallet: the wallet, store, market and referral APIs for kbve.com.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app
# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-wallet-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-wallet-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-wallet-sccache \
    --mount=type=cache,target=/app/target,id=kbve-wallet-target \
    cargo build --release -p kbve-wallet && \
    strip target/release/kbve-wallet && \
    cp target/release/kbve-wallet /app/kbve-wallet

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-wallet /app/kbve-wallet

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    RUST_LOG=info

EXPOSE 8080

ENTRYPOINT ["/app/kbve-wallet"]

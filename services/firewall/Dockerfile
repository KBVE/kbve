# check=skip=FromPlatformFlagConstDisallowed
# kbve-firewall: writes the firewall snapshot to Valkey.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-firewall-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-firewall-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-firewall-sccache \
    --mount=type=cache,target=/app/target,id=kbve-firewall-target \
    cargo build --release -p kbve-firewall && \
    strip target/release/kbve-firewall && \
    cp target/release/kbve-firewall /app/kbve-firewall

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-firewall /app/kbve-firewall

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    RUST_LOG=kbve_firewall=info,warn

EXPOSE 8080

ENTRYPOINT ["/app/kbve-firewall"]

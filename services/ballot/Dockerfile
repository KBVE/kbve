# check=skip=FromPlatformFlagConstDisallowed
# kbve-ballot: /api/v1/ballot for discord.sh.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-ballot-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-ballot-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-ballot-sccache \
    --mount=type=cache,target=/app/target,id=kbve-ballot-target \
    cargo build --release -p kbve-ballot && \
    strip target/release/kbve-ballot && \
    cp target/release/kbve-ballot /app/kbve-ballot

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-ballot /app/kbve-ballot

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    RUST_LOG=info

EXPOSE 8080

ENTRYPOINT ["/app/kbve-ballot"]

# check=skip=FromPlatformFlagConstDisallowed
# kbve-agent: the work queue machines take tasks from, and the spend ledger.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app
# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-agent-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-agent-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-agent-sccache \
    --mount=type=cache,target=/app/target,id=kbve-agent-target \
    cargo build --release -p kbve-agent && \
    strip target/release/kbve-agent && \
    cp target/release/kbve-agent /app/kbve-agent

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-agent /app/kbve-agent

ENV AGENT_ADDR=0.0.0.0:8080 \
    AGENT_LEDGER=/data/agent.db \
    RUST_LOG=kbve_agent=info

EXPOSE 8080

ENTRYPOINT ["/app/kbve-agent"]

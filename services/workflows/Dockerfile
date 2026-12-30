# check=skip=FromPlatformFlagConstDisallowed
# kbve-workflows: /api/workflows for kbve.com.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them -- and because the definitions in docs/workflowdb ship in
# the image, so a workflow changes with a release, never under a running one.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-workflows-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-workflows-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-workflows-sccache \
    --mount=type=cache,target=/app/target,id=kbve-workflows-target \
    cargo build --release -p kbve-workflows && \
    strip target/release/kbve-workflows && \
    cp target/release/kbve-workflows /app/kbve-workflows

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-workflows /app/kbve-workflows
COPY --from=builder --chown=10001:10001 /app/docs/workflowdb /app/workflowdb

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    RUST_LOG=info \
    WORKFLOWS_DIR=/app/workflowdb

EXPOSE 8080

ENTRYPOINT ["/app/kbve-workflows"]

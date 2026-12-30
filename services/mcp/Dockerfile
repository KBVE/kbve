# syntax=docker/dockerfile:1
# check=skip=FromPlatformFlagConstDisallowed
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS planner
ENV CARGO_INCREMENTAL=0

# The real workspace root with `members` narrowed to this image's crate, so
# workspace.package and workspace.dependencies still resolve.
COPY Cargo.toml /tmp/workspace-root.toml
RUN sed -e '/^members = \[/,/^\]/c\members = ["services/mcp", "crates/kbve-proto"]' \
        /tmp/workspace-root.toml > Cargo.toml
COPY Cargo.lock Cargo.lock
COPY services/mcp/Cargo.toml services/mcp/Cargo.toml
COPY crates/kbve-proto/Cargo.toml crates/kbve-proto/Cargo.toml
COPY services/mcp/src/ services/mcp/src/
COPY crates/kbve-proto/src/ crates/kbve-proto/src/
RUN cargo chef prepare --recipe-path recipe.json

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS cook
ENV CARGO_INCREMENTAL=0
COPY Cargo.toml /tmp/workspace-root.toml
RUN sed -e '/^members = \[/,/^\]/c\members = ["services/mcp", "crates/kbve-proto"]' \
        /tmp/workspace-root.toml > Cargo.toml
COPY Cargo.lock Cargo.lock
COPY services/mcp/Cargo.toml services/mcp/Cargo.toml
COPY crates/kbve-proto/Cargo.toml crates/kbve-proto/Cargo.toml
COPY --from=planner /app/recipe.json recipe.json
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=mcp-cargo-registry \
    --mount=type=cache,target=/usr/local/sccache,id=mcp-sccache \
    cargo chef cook --release --recipe-path recipe.json -p mcp

FROM cook AS builder
COPY services/mcp/Cargo.toml services/mcp/Cargo.toml
COPY crates/kbve-proto/ crates/kbve-proto/
COPY services/mcp/src/ services/mcp/src/
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=mcp-cargo-registry \
    --mount=type=cache,target=/usr/local/sccache,id=mcp-sccache \
    touch services/mcp/src/main.rs && \
    cargo build --release -p mcp && \
    strip target/release/mcp

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime
COPY --from=builder --chown=10001:10001 /app/target/release/mcp /app/mcp
ENV PORT=5700
ENV RUST_LOG=mcp=info,rmcp=warn
EXPOSE 5700
USER 10001:10001
ENTRYPOINT ["/app/mcp"]

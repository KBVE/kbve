# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# kbve-gate — auth reverse-proxy sidecar. Multi-stage cargo-chef build.
#
# Shared chisel base images:
#   ghcr.io/kbve/kbve/base-builder:0.2.8  (rust 1.101 + cargo-chef + sccache + mold)
#   ghcr.io/kbve/kbve/base-runtime:0.2.8  (scratch + chiselled Ubuntu 24.04 slices)
# ============================================================================

# [STAGE A] - Cargo Chef Planner
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS planner

COPY services/api/gate/Cargo.workspace.toml Cargo.toml
COPY Cargo.lock ./

COPY services/api/gate/Cargo.toml services/api/gate/Cargo.toml
COPY crates/jedi/Cargo.toml crates/jedi/Cargo.toml
COPY crates/kbve-proto/Cargo.toml crates/kbve-proto/Cargo.toml
COPY crates/kbve/Cargo.toml crates/kbve/Cargo.toml
COPY crates/bevy_supa/Cargo.toml crates/bevy_supa/Cargo.toml
COPY crates/holy/Cargo.toml crates/holy/Cargo.toml
COPY crates/holy-derive/Cargo.toml crates/holy-derive/Cargo.toml


RUN mkdir -p services/api/gate/src && echo "fn main() {}" > services/api/gate/src/main.rs && \
    mkdir -p crates/jedi/src && echo "" > crates/jedi/src/lib.rs && \
    mkdir -p crates/holy-derive/src && echo "" > crates/holy-derive/src/lib.rs && \
    mkdir -p crates/kbve-proto/src && echo "" > crates/kbve-proto/src/lib.rs && \
    mkdir -p crates/kbve/src && echo "" > crates/kbve/src/lib.rs && \
    mkdir -p crates/bevy_supa/src && echo "" > crates/bevy_supa/src/lib.rs && \
    mkdir -p crates/holy/src && echo "" > crates/holy/src/lib.rs

RUN cargo chef prepare --recipe-path recipe.json

# [STAGE B] - Cargo Chef Cook (cache external deps)
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder-deps
ENV CARGO_INCREMENTAL=0

COPY --from=planner /app/recipe.json recipe.json
COPY --from=planner /app/Cargo.toml /app/Cargo.lock ./
COPY --from=planner /app/services services
COPY --from=planner /app/crates crates

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-gate-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-gate-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-gate-sccache \
    cargo chef cook --release --recipe-path recipe.json -p kbve-gate

# [STAGE C] - Foundation (compile kbve + jedi + holy from source)
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS foundation
ENV CARGO_INCREMENTAL=0

COPY --from=builder-deps /app/target target
COPY --from=builder-deps /usr/local/cargo /usr/local/cargo

COPY --from=planner /app/Cargo.toml ./
COPY Cargo.lock ./

COPY services/api/gate/Cargo.toml services/api/gate/Cargo.toml
RUN mkdir -p services/api/gate/src && \
    echo "fn main() {}" > services/api/gate/src/main.rs


COPY crates/jedi crates/jedi
COPY crates/kbve-proto crates/kbve-proto
COPY crates/holy-derive crates/holy-derive
COPY crates/kbve crates/kbve
COPY crates/bevy_supa crates/bevy_supa
COPY crates/holy crates/holy

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-gate-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-gate-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-gate-sccache \
    cargo build --release -p kbve -p jedi -p holy

# [STAGE D] - Build Application
FROM foundation AS builder

COPY crates/jedi crates/jedi
COPY crates/kbve-proto crates/kbve-proto
COPY crates/holy-derive crates/holy-derive
COPY crates/kbve crates/kbve
COPY crates/bevy_supa crates/bevy_supa
COPY crates/holy crates/holy

COPY services/api/gate services/api/gate

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-gate-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-gate-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-gate-sccache \
    cargo build --release -p kbve-gate && \
    strip target/release/kbve-gate

# [STAGE Z] - Runtime
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/target/release/kbve-gate /app/kbve-gate

ENV GATE_LISTEN=0.0.0.0:5678
ENV RUST_LOG=info

EXPOSE 5678

ENTRYPOINT ["/app/kbve-gate"]

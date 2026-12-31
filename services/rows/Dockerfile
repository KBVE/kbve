# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# rows — Multi-stage Docker build
#
# Uses shared chisel base images:
#   ghcr.io/kbve/kbve/base-builder:0.2.8  (rust 1.101 + Node + pnpm + cargo-chef)
#   ghcr.io/kbve/kbve/base-runtime:0.2.8  (scratch + chiselled Ubuntu, jemalloc, libpq)
# ============================================================================

# ============================================================================
# Rust build stages
# ============================================================================

# [STAGE A] - Cargo Chef Planner
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS planner

COPY services/rows/Cargo.workspace.toml Cargo.toml
COPY Cargo.lock ./

COPY services/rows/Cargo.toml services/rows/Cargo.toml
COPY crates/jedi/Cargo.toml crates/jedi/Cargo.toml
COPY crates/kbve-proto/Cargo.toml crates/kbve-proto/Cargo.toml
COPY crates/kbve/Cargo.toml crates/kbve/Cargo.toml
COPY crates/bevy_supa/Cargo.toml crates/bevy_supa/Cargo.toml
COPY crates/holy/Cargo.toml crates/holy/Cargo.toml
COPY crates/holy-derive/Cargo.toml crates/holy-derive/Cargo.toml


RUN mkdir -p services/rows/src && echo "fn main() {}" > services/rows/src/main.rs && \
    mkdir -p crates/jedi/src && echo "" > crates/jedi/src/lib.rs && \
    mkdir -p crates/holy-derive/src && echo "" > crates/holy-derive/src/lib.rs && \
    mkdir -p crates/kbve-proto/src && echo "" > crates/kbve-proto/src/lib.rs && \
    mkdir -p crates/kbve/src && echo "" > crates/kbve/src/lib.rs && \
    mkdir -p crates/bevy_supa/src && echo "" > crates/bevy_supa/src/lib.rs && \
    mkdir -p crates/holy/src && echo "" > crates/holy/src/lib.rs

RUN cargo chef prepare --recipe-path recipe.json

# [STAGE B] - Cargo Chef Cook (Cache External Dependencies)
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder-deps
ENV CARGO_INCREMENTAL=0

COPY --from=planner /app/recipe.json recipe.json
COPY --from=planner /app/Cargo.toml /app/Cargo.lock ./
COPY --from=planner /app/services services
COPY --from=planner /app/crates crates

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=rows-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=rows-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=rows-sccache \
    cargo chef cook --release --recipe-path recipe.json -p rows

# [STAGE C] - Foundation Layer (Compile kbve + jedi from real source)
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS foundation
ENV CARGO_INCREMENTAL=0

COPY --from=builder-deps /app/target target
COPY --from=builder-deps /usr/local/cargo /usr/local/cargo

COPY --from=planner /app/Cargo.toml ./
COPY Cargo.lock ./

COPY services/rows/Cargo.toml services/rows/Cargo.toml
RUN mkdir -p services/rows/src && \
    echo "fn main() {}" > services/rows/src/main.rs


COPY crates/jedi crates/jedi
COPY crates/kbve-proto crates/kbve-proto
COPY crates/holy-derive crates/holy-derive
COPY crates/kbve crates/kbve
COPY crates/bevy_supa crates/bevy_supa
COPY crates/holy crates/holy

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=rows-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=rows-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=rows-sccache \
    cargo build --release -p kbve -p jedi -p holy

# ============================================================================
# [STAGE D] - Build Application
# ============================================================================
FROM foundation AS builder
ARG DEBIAN_FRONTEND=noninteractive

# Ensure make is available for tikv-jemalloc-sys compilation (build from source)
RUN dpkg -s make >/dev/null 2>&1 || \
    (apt-get update && apt-get install -y --no-install-recommends make && rm -rf /var/lib/apt/lists/*)

COPY crates/jedi crates/jedi
COPY crates/kbve-proto crates/kbve-proto
COPY crates/holy-derive crates/holy-derive
COPY crates/kbve crates/kbve
COPY crates/bevy_supa crates/bevy_supa
COPY crates/holy crates/holy

COPY services/rows services/rows

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=rows-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=rows-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=rows-sccache \
    cargo build --release -p rows --features jemalloc && \
    strip target/release/rows

# ============================================================================
# [STAGE Z] - Runtime Image (shared chisel base)
# ============================================================================
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/target/release/rows /app/rows


ENV HTTP_HOST=0.0.0.0
ENV HTTP_PORT=4322
ENV RUST_LOG=rows=info,tower_http=info

# REST on 4322, gRPC on 4323.
EXPOSE 4322
EXPOSE 4323

ENTRYPOINT ["/app/rows"]

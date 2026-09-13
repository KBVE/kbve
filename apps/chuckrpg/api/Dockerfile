# ============================================================================
# axum-chuckrpg Dockerfile
# Uses ghcr.io/kbve/chisel-ubuntu-axum for pre-built builder + runtime
# ============================================================================

# ============================================================================
# [STAGE A] - Build Astro Static Site (uses builder's Node.js + pnpm)
# ============================================================================
FROM ghcr.io/kbve/chisel-ubuntu-axum:24.04.13-builder AS astro-builder

WORKDIR /app

COPY package.json pnpm-lock.yaml pnpm-workspace.yaml tsconfig.base.json ./

RUN --mount=type=cache,target=/root/.local/share/pnpm/store/v3,id=pnpm-store \
    pnpm install --frozen-lockfile

COPY packages/npm/astro/ packages/npm/astro/
COPY packages/npm/droid/ packages/npm/droid/
COPY packages/npm/laser/ packages/npm/laser/
COPY packages/npm/chat/ packages/npm/chat/
COPY packages/npm/core/ packages/npm/core/
COPY packages/npm/rn/ packages/npm/rn/
COPY packages/npm/rn-astro/ packages/npm/rn-astro/

COPY packages/data/codegen/generated/ packages/data/codegen/generated/

COPY apps/chuckrpg/web/ apps/chuckrpg/web/
# The site footer stamps the build it came from. version.toml is the fallback
# for a local `moon run axum-chuckrpg:container`, which has no build-arg; the
# image build gets the resolved release version below, since version.toml lags
# a publish by one commit.
COPY apps/chuckrpg/version.toml apps/chuckrpg/version.toml

# Value-less on purpose: the publish workflow forwards the version it is about
# to tag the image with, and a local build leaves it empty and falls back.
ARG PUBLIC_BUILD_VERSION=
ARG PUBLIC_BUILD_COMMIT=
ENV PUBLIC_BUILD_VERSION=$PUBLIC_BUILD_VERSION
ENV PUBLIC_BUILD_COMMIT=$PUBLIC_BUILD_COMMIT

WORKDIR /app/apps/chuckrpg/web
RUN --mount=type=cache,target=/tmp/astro-cache,id=astro-chuckrpg-cache,sharing=locked \
    cp -a /tmp/astro-cache/. .astro/ 2>/dev/null || true && \
    npx astro sync && \
    UV_THREADPOOL_SIZE=4 NODE_OPTIONS="--max-old-space-size=8192" npx astro build && \
    cp -a .astro/. /tmp/astro-cache/ 2>/dev/null || true

# ============================================================================
# [STAGE B] - Precompress Static Assets
# ============================================================================
FROM --platform=linux/amd64 ubuntu:24.04 AS astro-precompressor

RUN apt-get update && \
    apt-get install -y --no-install-recommends gzip brotli && \
    rm -rf /var/lib/apt/lists/*

COPY --from=astro-builder /app/dist/apps/astro-chuckrpg /static

WORKDIR /static
RUN find . -type f \( \
        -name "*.css" -o \
        -name "*.js" -o \
        -name "*.json" -o \
        -name "*.svg" -o \
        -name "*.xml" -o \
        -name "*.txt" -o \
        -name "*.html" \
    \) -print0 | \
    xargs -0 -P "$(nproc)" -n 1 sh -c ' \
        gzip -9 -f -k "$1" && \
        brotli -q 9 -f --keep "$1" \
    ' _ && \
    echo "Precompression complete (brotli-9 + gzip-9, parallel x $(nproc))"

# ============================================================================
# [STAGE C] - Cargo Chef Planner
# ============================================================================
FROM ghcr.io/kbve/chisel-ubuntu-axum:24.04.13-builder AS planner

# sccache 0.14.0 refuses to wrap rustc unless CARGO_INCREMENTAL is explicitly 0.
# Cargo-chef's first probe is `sccache rustc -vV`, which trips this guard.
ENV CARGO_INCREMENTAL=0

WORKDIR /app

COPY apps/chuckrpg/api/Cargo.workspace.toml Cargo.toml
COPY Cargo.lock ./

COPY apps/chuckrpg/api/Cargo.toml apps/chuckrpg/api/Cargo.toml
COPY crates/jedi/Cargo.toml crates/jedi/Cargo.toml
COPY crates/kbve-proto/Cargo.toml crates/kbve-proto/Cargo.toml
COPY crates/holy/Cargo.toml crates/holy/Cargo.toml
COPY crates/holy-derive/Cargo.toml crates/holy-derive/Cargo.toml
COPY crates/kbve/Cargo.toml crates/kbve/Cargo.toml
COPY crates/bevy_supa/Cargo.toml crates/bevy_supa/Cargo.toml
COPY crates/bevy_kbve_net/Cargo.toml crates/bevy_kbve_net/Cargo.toml
COPY crates/bevy_npc/Cargo.toml crates/bevy_npc/Cargo.toml
# bevy_kbve_net carries an optional path dep on bevy_tasker behind the
# "creatures" feature. cargo chef prepare reads every member manifest
# fully — including optional path deps — so the bevy_tasker manifest
# must exist on disk even though we never enable the feature here.
COPY crates/bevy_tasker/Cargo.toml crates/bevy_tasker/Cargo.toml

COPY packages/data/proto packages/data/proto

RUN mkdir -p apps/chuckrpg/api/src && echo "fn main() {}" > apps/chuckrpg/api/src/main.rs && \
    mkdir -p crates/jedi/src && echo "" > crates/jedi/src/lib.rs && \
    mkdir -p crates/kbve-proto/src && echo "" > crates/kbve-proto/src/lib.rs && \
    mkdir -p crates/holy/src && echo "" > crates/holy/src/lib.rs && \
    mkdir -p crates/holy-derive/src && echo "" > crates/holy-derive/src/lib.rs && \
    mkdir -p crates/kbve/src && echo "" > crates/kbve/src/lib.rs && \
    mkdir -p crates/bevy_supa/src && echo "" > crates/bevy_supa/src/lib.rs && \
    mkdir -p crates/bevy_kbve_net/src && echo "" > crates/bevy_kbve_net/src/lib.rs && \
    mkdir -p crates/bevy_npc/src && echo "" > crates/bevy_npc/src/lib.rs && \
    mkdir -p crates/bevy_tasker/src && echo "" > crates/bevy_tasker/src/lib.rs

RUN cargo chef prepare --recipe-path recipe.json

# ============================================================================
# [STAGE D] - Cargo Chef Cook (Cache External Dependencies)
# ============================================================================
FROM ghcr.io/kbve/chisel-ubuntu-axum:24.04.13-builder AS builder-deps

# sccache 0.14.0 refuses to wrap rustc unless CARGO_INCREMENTAL is explicitly 0.
# The builder image now sets this by default, but keep an explicit override
# here so this Dockerfile is correct even if rebuilt against an older builder
# tag that predates the upstream fix.
ENV CARGO_INCREMENTAL=0

WORKDIR /app

COPY --from=planner /app/recipe.json recipe.json
COPY --from=planner /app/Cargo.toml /app/Cargo.lock ./
COPY --from=planner /app/apps apps
COPY --from=planner /app/packages packages

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo chef cook --release --recipe-path recipe.json -p axum-chuckrpg

# ============================================================================
# [STAGE E] - Foundation Layer (Compile kbve + jedi from real source)
# ============================================================================
FROM ghcr.io/kbve/chisel-ubuntu-axum:24.04.13-builder AS foundation

# sccache 0.14.0 refuses to wrap rustc unless CARGO_INCREMENTAL is explicitly 0.
# The builder image now sets this by default, but keep an explicit override
# here so this stage is correct even when rebuilt against an older builder.
ENV CARGO_INCREMENTAL=0

WORKDIR /app

COPY --from=builder-deps /app/target target
COPY --from=builder-deps /usr/local/cargo /usr/local/cargo

COPY --from=planner /app/Cargo.toml ./
COPY Cargo.lock ./

COPY apps/chuckrpg/api/Cargo.toml apps/chuckrpg/api/Cargo.toml
RUN mkdir -p apps/chuckrpg/api/src && \
    echo "fn main() {}" > apps/chuckrpg/api/src/main.rs

COPY packages/data/proto packages/data/proto

COPY crates/jedi crates/jedi
COPY crates/kbve-proto crates/kbve-proto
COPY packages/proto packages/proto
COPY crates/holy crates/holy
COPY crates/holy-derive crates/holy-derive
COPY crates/kbve crates/kbve
COPY crates/bevy_supa crates/bevy_supa
COPY crates/bevy_kbve_net crates/bevy_kbve_net
COPY crates/bevy_npc crates/bevy_npc
# bevy_kbve_net's optional bevy_tasker path dep — cargo resolves the
# manifest even when the feature is off, so the source must exist on
# disk. Copying the real crate is safer than a stub here because the
# cached target/ inherited from chef cook references the same on-disk
# fingerprint.
COPY crates/bevy_tasker crates/bevy_tasker

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --release -p kbve -p jedi -p holy -p bevy_kbve_net -p bevy_npc

# ============================================================================
# [STAGE F] - Build Application
# ============================================================================
FROM foundation AS builder

# Astro build output (precompressed) -> placed into templates/dist
COPY --from=astro-precompressor /static /app/apps/chuckrpg/api/templates/dist

# Foundation crate source (cargo needs source to verify fingerprints)
COPY packages/data/proto packages/data/proto
COPY crates/jedi crates/jedi
COPY crates/kbve-proto crates/kbve-proto
COPY packages/proto packages/proto
COPY crates/holy crates/holy
COPY crates/holy-derive crates/holy-derive
COPY crates/kbve crates/kbve
COPY crates/bevy_supa crates/bevy_supa
COPY crates/bevy_kbve_net crates/bevy_kbve_net
COPY crates/bevy_npc crates/bevy_npc
COPY crates/bevy_tasker crates/bevy_tasker

# Application source (most frequently changing — placed last for cache)
COPY apps/chuckrpg/api apps/chuckrpg/api

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --release -p axum-chuckrpg && \
    strip target/release/axum-chuckrpg

# ============================================================================
# [STAGE Z] - Runtime Image (pre-built chisel + jemalloc + libpq)
# ============================================================================
FROM ghcr.io/kbve/chisel-ubuntu-axum:24.04.13 AS runtime

WORKDIR /app

COPY --from=builder --chown=10001:10001 /app/target/release/axum-chuckrpg /app/axum-chuckrpg

COPY --from=builder --chown=10001:10001 /app/apps/chuckrpg/api/templates/dist /app/templates/dist

ENV HTTP_HOST=0.0.0.0
ENV HTTP_PORT=4322
ENV RUST_LOG=info

EXPOSE 4322

ENTRYPOINT ["/app/axum-chuckrpg"]

# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# jobboard
#
# jobs.kbve.com: the axum API with the Astro site baked into the binary by
# rust-embed, so astro/dist has to exist before cargo compiles server/.
#
# Context is the workspace root: cargo has to load the whole workspace to build
# one member, and pnpm has to read every member manifest to resolve one
# package. .dockerignore drops node_modules, dist and target, which is why each
# stage installs rather than copies them.
# ============================================================================

# ── Site ────────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS web

WORKDIR /app

COPY . .

RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    pnpm install --frozen-lockfile --filter @kbve/jobboard... && \
    cd apps/jobboard && ../../node_modules/.bin/astro build --root astro

# ── Server ──────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .
COPY --from=web /app/apps/jobboard/astro/dist apps/jobboard/astro/dist

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=jobboard-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=jobboard-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=jobboard-sccache \
    --mount=type=cache,target=/app/target,id=jobboard-target \
    cargo build --release -p jobboard && \
    strip target/release/jobboard && \
    cp target/release/jobboard /app/jobboard

# ── Runtime ─────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/jobboard /app/jobboard

ENV HTTP_HOST=0.0.0.0
ENV HTTP_PORT=5400
ENV RUST_LOG=jobboard=info,tower_http=info

EXPOSE 5400

ENTRYPOINT ["/app/jobboard"]

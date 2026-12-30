# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# memesh-web
#
# meme.sh: the Astro build output, and the axum that hands it out and answers
# /api/v1. One image, because the site and the process serving it have no
# separate lifecycle -- and because the API is same-origin by design, which is
# what lets the browser send its session cookie-free bearer to a path rather
# than to a second host with its own CORS conversation.
#
# Built FROM the workspace's own base images: base-builder carries both
# toolchains, and brotli and gzip for the precompression pass.
#
# Context is the workspace root: cargo has to load the whole workspace to build
# one member of it, and pnpm has to read every member manifest to resolve one
# package. .dockerignore drops node_modules, dist and target, which is why each
# stage installs rather than copies them.
# ============================================================================

# ── Astro ───────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS astro

WORKDIR /app

COPY . .

# proto-to-zod first: the content collections validate against the schemas it
# generates, so a build without it fails on the first content page.
RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    pnpm install --frozen-lockfile --filter @kbve/memesh... && \
    node apps/memesh/web/codegen/proto-to-zod.mjs && \
    ./node_modules/.bin/astro build --root apps/memesh/web

# ── Precompression ──────────────────────────────────────────────────────────
#
# Both encodings, ahead of time: tower-http serves the .br or .gz beside a file
# when the request allows it, and compressing on every hit is work already done
# here. `--keep` leaves the plain file for clients that ask for no encoding.
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS precompress

COPY --from=astro /app/apps/memesh/web/dist /static

WORKDIR /static
RUN find . -type f \( \
        -name "*.css" -o \
        -name "*.js" -o \
        -name "*.json" -o \
        -name "*.svg" -o \
        -name "*.wasm" -o \
        -name "*.xml" -o \
        -name "*.txt" -o \
        -name "*.html" \
    \) -print0 | \
    xargs -0 -P "$(nproc)" -n 1 sh -c 'gzip -9 -f -k "$1" && brotli -q 9 -f --keep "$1"' _

# ── Server ──────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

# target/ is a cache mount rather than a layer: it is the expensive thing to
# rebuild and the useless thing to ship, so the binary is copied out before the
# stage ends.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=memesh-web-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=memesh-web-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=memesh-web-sccache \
    --mount=type=cache,target=/app/target,id=memesh-web-target \
    cargo build --release -p memesh-web && \
    strip target/release/memesh-web && \
    cp target/release/memesh-web /app/memesh-web

# ── Runtime ─────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/memesh-web /app/memesh-web
COPY --from=precompress --chown=10001:10001 /static /app/dist

# PORT rather than HTTP_PORT because that is what the deployment sets, and what
# the KBVE image before this one read. STATIC_DIR matches the crate's own
# default and is set anyway: the path the image lays down and the path the
# process reads are two decisions, and a container that 404s everything is how
# you find out they disagreed.
ENV HTTP_HOST=0.0.0.0 \
    PORT=4321 \
    STATIC_DIR=/app/dist \
    STATIC_PRECOMPRESSED=1 \
    RUST_LOG=info

EXPOSE 4321

ENTRYPOINT ["/app/memesh-web"]

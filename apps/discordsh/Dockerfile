# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# discordsh-web
#
# The website: the Astro build output and the axum that hands it out. One
# image, because a static site and the process serving it have no separate
# lifecycle -- a new page is a new binary's worth of deploy either way.
#
# Not the whole of discord.sh. The site calls /api/servers/list and
# /api/servers/submit same-origin, and that axum is still only in the old tree;
# the gateway sends that prefix to the image that has it, and everything else
# here. See kube/discordsh/manifests/httproute.yaml.
#
# Built FROM the workspace's own base images -- base-builder carries both
# toolchains and the compressors, base-runtime is scratch plus chiseled Ubuntu
# slices. Context is the workspace root: cargo has to load the whole workspace
# to build one member of it, and pnpm has to read every member manifest to
# resolve one package, which is why each stage installs rather than copies.
# ============================================================================

# ── Astro ───────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS astro

WORKDIR /app

COPY . .

RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    pnpm install --frozen-lockfile --filter @kbve/discordsh... && \
    ./node_modules/.bin/astro build --root apps/discordsh/web

# ── Precompress ─────────────────────────────────────────────────────────────
#
# Once here rather than per request: the server's job at runtime is to pick the
# encoding off Accept-Encoding and send the file. `--keep` leaves the plain
# file for clients that ask for no encoding at all.
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS precompress

COPY --from=astro /app/apps/discordsh/web/dist /static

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
    xargs -0 -P "$(nproc)" -n 1 sh -c 'gzip -9 -f -k "$1" && brotli -q 9 -f --keep "$1"' _

# ── Server ──────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app
ENV CARGO_TARGET_DIR=/app/target

COPY . .

# target/ is a cache mount rather than a layer: it is the expensive thing to
# rebuild and the useless thing to ship, so the binary is copied out before the
# stage ends.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=discordsh-web-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=discordsh-web-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=discordsh-web-sccache \
    --mount=type=cache,target=/app/target,id=discordsh-web-target \
    cargo build --release -p discordsh-web && \
    strip target/release/discordsh-web && \
    cp target/release/discordsh-web /app/discordsh-web

# ── Runtime ─────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/discordsh-web /app/discordsh-web
COPY --from=precompress --chown=10001:10001 /static /app/dist

# STATIC_DIR matches the crate's own default and is set anyway, because the
# path the image lays down and the path the process reads are two decisions and
# a container that 404s everything is how you find out they disagreed.
#
# 4321 is the port the Service already targets, so replacing the old image is
# an image line and nothing else.
ENV HTTP_HOST=0.0.0.0 \
    HTTP_PORT=4321 \
    STATIC_DIR=/app/dist \
    STATIC_PRECOMPRESSED=1 \
    RUST_LOG=info

EXPOSE 4321

ENTRYPOINT ["/app/discordsh-web"]

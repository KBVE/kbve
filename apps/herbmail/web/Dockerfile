# ============================================================================
# herbmail-web — the herbmail.com site, served on its own
#
# The same site apps/herbmail/api bundles today. herbmail-api embeds the built
# dist and serves it from axum alongside /mail/* and the Stalwart hook; this
# image serves only the site, so the API can move to services/mail (which has
# no Astro router by design) without herbmail.com going with it.
#
# Stages A and B are lifted from apps/herbmail/api/Dockerfile deliberately,
# byte-for-byte where they can be, so the site in this image is the same
# artifact herbmail-api would have produced. They diverge only at the runtime:
# there, a Rust binary; here, Caddy.
#
# Build context is the workspace root, as herbmail-api's is.
# ============================================================================

# ============================================================================
# [STAGE A] - Build Astro Static Site
# ============================================================================
FROM --platform=linux/amd64 ghcr.io/kbve/chisel-ubuntu-axum:24.04.13-builder AS astro-builder

WORKDIR /app

COPY package.json pnpm-lock.yaml pnpm-workspace.yaml tsconfig.base.json ./

RUN --mount=type=cache,target=/root/.local/share/pnpm/store/v3,id=pnpm-store \
    pnpm install --frozen-lockfile

COPY packages/npm/astro/ packages/npm/astro/
COPY packages/npm/droid/ packages/npm/droid/
COPY packages/npm/core/ packages/npm/core/
COPY packages/npm/rn/ packages/npm/rn/
COPY packages/npm/rn-astro/ packages/npm/rn-astro/

COPY packages/data/codegen/generated/ packages/data/codegen/generated/

COPY apps/herbmail/web/ apps/herbmail/web/

# The site renders the API version in its footer, and the crate manifest is the
# only place that version lives. Copied in so the astro build can read it, the
# same way herbmail-api's build does -- dropping it fails the build rather than
# rendering a blank.
COPY apps/herbmail/api/Cargo.toml /app/apps/herbmail/api/Cargo.toml

WORKDIR /app/apps/herbmail/web
RUN --mount=type=cache,target=/tmp/astro-cache,id=herbmail-web-cache,sharing=locked \
    cp -a /tmp/astro-cache/. .astro/ 2>/dev/null || true && \
    npx astro sync && \
    UV_THREADPOOL_SIZE=4 NODE_OPTIONS="--max-old-space-size=4096" npx astro build && \
    cp -a .astro/. /tmp/astro-cache/ 2>/dev/null || true

# ============================================================================
# [STAGE B] - Precompress Static Assets
# ============================================================================
FROM --platform=linux/amd64 ubuntu:24.04 AS astro-precompressor

RUN apt-get update && \
    apt-get install -y --no-install-recommends gzip brotli && \
    rm -rf /var/lib/apt/lists/*

COPY --from=astro-builder /app/dist/apps/herbmail-web /static

WORKDIR /static
RUN find . -type f \( \
        -name "*.css" -o \
        -name "*.js" -o \
        -name "*.json" -o \
        -name "*.svg" -o \
        -name "*.xml" -o \
        -name "*.txt" -o \
        -name "*.html" \
    \) ! -path "*/askama/*" -print0 | \
    xargs -0 -P "$(nproc)" -n 1 sh -c ' \
        gzip -9 -f -k "$1" && \
        brotli -q 9 -f --keep "$1" \
    ' _ && \
    echo "Precompression complete (brotli-9 + gzip-9, parallel x $(nproc))"

# ============================================================================
# [STAGE C] - Runtime
#
# Caddy rather than nginx because stage B writes .br alongside .gz, and
# nginx can serve pre-compressed gzip out of the box but needs a third-party
# module for brotli. Caddy's file_server serves both natively, so the
# precompression above is not half wasted.
# ============================================================================
FROM --platform=linux/amd64 caddy:2.10-alpine

COPY --from=astro-precompressor /static /srv
COPY apps/herbmail/web/Caddyfile /etc/caddy/Caddyfile

# Matches herbmail-api's runtime user so the two are interchangeable to the
# PodSecurity admission policy.
USER 10001:10001

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD ["caddy", "version"]

CMD ["caddy", "run", "--config", "/etc/caddy/Caddyfile", "--adapter", "caddyfile"]

# cityvote-web: the Astro build of cityvote.com, precompressed, served by its
# own axum. Built from the workspace root, as herbmail-web is.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS astro

WORKDIR /app

COPY . .

RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    pnpm install --frozen-lockfile --filter @kbve/cityvote... && \
    ./node_modules/.bin/astro build --root apps/cityvote/web

# ── Precompression ──────────────────────────────────────────────────────────
#
# Both encodings, ahead of time: tower-http serves the .br or .gz beside a file
# when the request allows it, and compressing on every hit is work already done
# here. `--keep` leaves the plain file for clients that ask for no encoding.
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS precompress

COPY --from=astro /app/apps/cityvote/web/dist /static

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
ENV CARGO_TARGET_DIR=/app/target

COPY . .

# target/ is a cache mount rather than a layer: it is the expensive thing to
# rebuild and the useless thing to ship, so the binary is copied out before the
# stage ends.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=cityvote-web-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=cityvote-web-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=cityvote-web-sccache \
    --mount=type=cache,target=/app/target,id=cityvote-web-target \
    cargo build --release -p cityvote-web && \
    strip target/release/cityvote-web && \
    cp target/release/cityvote-web /app/cityvote-web

# ── Runtime ─────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/cityvote-web /app/cityvote-web
COPY --from=precompress --chown=10001:10001 /static /app/dist

# STATIC_DIR matches the crate's own default and is set anyway: the path the
# image lays down and the path the process reads are two decisions, and a
# container that 404s everything is how you find out they disagreed.
ENV HTTP_HOST=0.0.0.0 \
    PORT=4321 \
    STATIC_DIR=/app/dist \
    STATIC_PRECOMPRESSED=1 \
    RUST_LOG=info

EXPOSE 4321

ENTRYPOINT ["/app/cityvote-web"]

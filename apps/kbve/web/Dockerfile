# kbve-web: kbve.com's Astro build and the axum that hands it out. Nothing in this
# image holds a credential. Built from the workspace root: most pages are docs/.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS astro

WORKDIR /app

COPY . .

# 7600 pages in one build run past node's default heap.
RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    pnpm install --frozen-lockfile --filter @kbve/kbve-web... && \
    if [ -s .sitemap-lastmod.json ]; then export SITEMAP_LASTMOD_FILE=/app/.sitemap-lastmod.json; fi && \
    NODE_OPTIONS=--max-old-space-size=8192 UV_THREADPOOL_SIZE=4 \
    ./node_modules/.bin/astro build --root apps/kbve/web

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS precompress

COPY --from=astro /app/apps/kbve/web/dist /static

WORKDIR /static
RUN find . -type f \( -name "*.css" -o -name "*.js" -o -name "*.json" -o -name "*.svg" -o -name "*.wasm" -o -name "*.xml" -o -name "*.txt" -o -name "*.html" \) -print0 | \
    xargs -0 -P "$(nproc)" -n 1 sh -c 'gzip -9 -n -f -k "$1" && brotli -q 9 -f --keep "$1"' _

# A page ships as its compressed pair alone; the server unpacks one for a client
# that takes neither. Plain stay what is read as files: the forum and profile
# images copy askama/ and 404.html, and the server loads 404.html at boot.
RUN find . -type f -name "*.html" ! -path "./askama/*" ! -path "./404.html" \
        -exec sh -c 'for f; do [ -s "$f.gz" ] && [ -s "$f.br" ] && rm "$f" || exit 1; done' _ {} +

# kbve-cdn copies every bundle this lists, so old pages keep their scripts after a release.
RUN cd _kbve && find . -maxdepth 1 -type f -printf '%f\n' > /tmp/release && mv /tmp/release .release

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

COPY . .
ENV CARGO_TARGET_DIR=/app/target

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-web-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-web-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-web-sccache \
    --mount=type=cache,target=/app/target,id=kbve-web-target \
    cargo build --release -p kbve-web && \
    strip target/release/kbve-web && \
    cp target/release/kbve-web /app/kbve-web

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-web /app/kbve-web
COPY --from=precompress --chown=10001:10001 /static /app/dist

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    STATIC_DIR=/app/dist \
    STATIC_PRECOMPRESSED=1 \
    RUST_LOG=info

EXPOSE 8080

ENTRYPOINT ["/app/kbve-web"]

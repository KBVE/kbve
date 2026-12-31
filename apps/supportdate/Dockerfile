FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS astro

WORKDIR /app

COPY . .

RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    pnpm install --frozen-lockfile --filter @kbve/supportdate... && \
    ./node_modules/.bin/astro --root apps/supportdate/web build

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS precompress

COPY --from=astro /app/apps/supportdate/web/dist /static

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

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=supportdate-web-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=supportdate-web-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=supportdate-web-sccache \
    --mount=type=cache,target=/app/dist/target,id=supportdate-web-target \
    cargo build --release -p supportdate-web && \
    strip dist/target/release/supportdate-web && \
    cp dist/target/release/supportdate-web /app/supportdate-web

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/supportdate-web /app/supportdate-web
COPY --from=precompress --chown=10001:10001 /static /app/dist

ENV HTTP_HOST=0.0.0.0 \
    PORT=4321 \
    STATIC_DIR=/app/dist \
    STATIC_PRECOMPRESSED=1 \
    RUST_LOG=info

EXPOSE 4321

ENTRYPOINT ["/app/supportdate-web"]

# check=skip=FromPlatformFlagConstDisallowed
# rareicon-web: rareicon.com, with the game's browser build at /play. One origin,
# as the game's threads need cross-origin isolation, which is set per origin.
# Built from the workspace root.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS astro

WORKDIR /app

COPY . .

# The icon catalog's 1200 pages run past node's default heap.
RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    pnpm install --frozen-lockfile --filter @kbve/rareicon-web... && \
    node apps/rareicon/web/codegen/proto-to-zod.mjs && \
    if [ -s .sitemap-lastmod.json ]; then export SITEMAP_LASTMOD_FILE=/app/.sitemap-lastmod.json; fi && \
    NODE_OPTIONS="--max-old-space-size=8192" \
    ./node_modules/.bin/astro build --root apps/rareicon/web/astro

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS wasm

# Builds in one image share the host's network, so each names its own sccache port.
ENV SCCACHE_SERVER_PORT=4227 \
    CARGO_TARGET_DIR=/app/target \
    CARGO_PROFILE_RELEASE_LTO=thin \
    NIGHTLY=nightly-2026-10-30

WORKDIR /app

COPY . .

# The licensed sprites, packed. CI fetches the file from the LFS server first.
RUN sh tools/assert-spritepack.sh apps/rareicon/game/published/assets.pak && \
    cp apps/rareicon/game/published/assets.pak apps/rareicon/game/assets.pak

ARG BINARYEN_VERSION=133
ARG BINARYEN_SHA256=2dc9c7813f5375db93d96ead4b78222fcc3e2677bbb832297af4797782a37489
RUN curl -fsSL "https://github.com/WebAssembly/binaryen/releases/download/version_${BINARYEN_VERSION}/binaryen-version_${BINARYEN_VERSION}-x86_64-linux.tar.gz" -o /tmp/binaryen.tar.gz && \
    echo "${BINARYEN_SHA256}  /tmp/binaryen.tar.gz" | sha256sum -c - && \
    tar -xzf /tmp/binaryen.tar.gz -C /usr/local/bin --strip-components=2 \
        "binaryen-version_${BINARYEN_VERSION}/bin/wasm-opt" && \
    rm /tmp/binaryen.tar.gz

# Nightly, because std is rebuilt for shared memory, which the web workers need.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=rareicon-wasm-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=rareicon-wasm-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=rareicon-wasm-sccache \
    --mount=type=cache,target=/app/target,id=rareicon-wasm-target \
    rustup target add wasm32-unknown-unknown && \
    rustup toolchain install "$NIGHTLY" --profile minimal --component rust-src && \
    rustup target add wasm32-unknown-unknown --toolchain "$NIGHTLY" && \
    RUSTC_WRAPPER= cargo install wasm-bindgen-cli \
        --version "$(sed -n "s/^wasm-bindgen = .*version = .=\([0-9.]*\).*/\1/p" Cargo.toml)" \
        --locked && \
    OUT_DIR=/game OUT_DIR_GL2=/game-gl2 sh apps/rareicon/game/wasm.sh

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS precompress

COPY --from=astro /app/apps/rareicon/web/astro/dist /static
COPY --from=wasm /game /static/play/build
COPY --from=wasm /game-gl2 /static/play/build-gl2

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

ENV SCCACHE_SERVER_PORT=4228 \
    CARGO_TARGET_DIR=/app/target

WORKDIR /app

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=rareicon-web-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=rareicon-web-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=rareicon-web-sccache \
    --mount=type=cache,target=/app/target,id=rareicon-web-target \
    cargo build --release -p rareicon-web && \
    strip target/release/rareicon-web && \
    cp target/release/rareicon-web /app/rareicon-web

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/rareicon-web /app/rareicon-web
COPY --from=precompress --chown=10001:10001 /static /app/dist

ENV HTTP_HOST=0.0.0.0 \
    HTTP_PORT=4323 \
    STATIC_DIR=/app/dist \
    STATIC_PRECOMPRESSED=1 \
    RUST_LOG=info

EXPOSE 4323

ENTRYPOINT ["/app/rareicon-web"]

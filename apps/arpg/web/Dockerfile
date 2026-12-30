# arpg-web: the arpg client's three bundles, precompressed, served by its own
# axum. Built from the workspace root; CI has already fetched the LFS files
# in public/assets/arcade/arpg.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS web

WORKDIR /app

COPY . .

# Public values baked into the bundles; the Discord client id is the arpg
# Discord application's, whose secret stays server-side.
ARG PUBLIC_ARPG_GAME_WS=wss://arpg.kbve.com/ws
ARG PUBLIC_SUPABASE_URL=https://supabase.kbve.com
ARG PUBLIC_DISCORD_CLIENT_ID=1518418263535653016
ENV PUBLIC_ARPG_GAME_WS=$PUBLIC_ARPG_GAME_WS \
    PUBLIC_SUPABASE_URL=$PUBLIC_SUPABASE_URL \
    PUBLIC_DISCORD_CLIENT_ID=$PUBLIC_DISCORD_CLIENT_ID \
    PUBLIC_ARPG_LOCAL=false

RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    test ! -n "$(grep -rl '^version https://git-lfs' apps/arpg/web/public/assets/arcade/arpg)" && \
    pnpm install --frozen-lockfile --filter @kbve/arpg-web... && \
    cd apps/arpg/web && \
    ../../../node_modules/.bin/vite build && \
    ../../../node_modules/.bin/vite build --mode embed && \
    ../../../node_modules/.bin/vite build --mode discord

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS precompress

COPY --from=web /app/apps/arpg/web/dist /static

WORKDIR /static
RUN find . -type f \( -name "*.css" -o -name "*.js" -o -name "*.json" -o -name "*.svg" -o -name "*.html" \) -print0 | \
    xargs -0 -P "$(nproc)" -n 1 sh -c 'gzip -9 -f -k "$1" && brotli -q 9 -f --keep "$1"' _

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

COPY . .
ENV CARGO_TARGET_DIR=/app/target

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=arpg-web-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=arpg-web-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=arpg-web-sccache \
    --mount=type=cache,target=/app/target,id=arpg-web-target \
    cargo build --release -p arpg-web && \
    strip target/release/arpg-web && \
    cp target/release/arpg-web /app/arpg-web

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/arpg-web /app/arpg-web
COPY --from=precompress --chown=10001:10001 /static /app/dist

ENV STATIC_DIR=/app/dist \
    PORT=5402 \
    RUST_LOG=info

EXPOSE 5402

ENTRYPOINT ["/app/arpg-web"]

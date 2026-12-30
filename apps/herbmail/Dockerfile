# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# herbmail-web
#
# herbmail.com: the Astro build output, and the axum that hands it out. No API
# half -- /mail is services/mail's, and the gateway routes it there -- so
# nothing in this image holds a credential or talks to a database.
#
# Built FROM the workspace's own base images, as memesh-web and rareicon-web
# are. It served from Caddy for one release; the binary is one crate, it runs
# on the same scratch runtime as everything else here, and it carries no file
# capabilities -- which is what broke the Caddy image under the pod's
# `allowPrivilegeEscalation: false`.
#
# Context is the workspace root: cargo has to load the whole workspace to build
# one member, and pnpm has to read every member manifest to resolve one
# package. .dockerignore drops node_modules, dist and target, which is why each
# stage installs rather than copies them.
# ============================================================================

# ── Astro ───────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS astro

WORKDIR /app

COPY . .

RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=pnpm-store \
    pnpm install --frozen-lockfile --filter @kbve/herbmail... && \
    ./node_modules/.bin/astro build --root apps/herbmail/web

# ── Precompression ──────────────────────────────────────────────────────────
#
# Both encodings, ahead of time: tower-http serves the .br or .gz beside a file
# when the request allows it, and compressing on every hit is work already done
# here. `--keep` leaves the plain file for clients that ask for no encoding.
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS precompress

COPY --from=astro /app/apps/herbmail/web/dist /static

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
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=herbmail-web-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=herbmail-web-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=herbmail-web-sccache \
    --mount=type=cache,target=/app/target,id=herbmail-web-target \
    cargo build --release -p herbmail-web && \
    strip target/release/herbmail-web && \
    cp target/release/herbmail-web /app/herbmail-web

# ── Runtime ─────────────────────────────────────────────────────────────────
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/herbmail-web /app/herbmail-web
COPY --from=precompress --chown=10001:10001 /static /app/dist

# STATIC_DIR matches the crate's own default and is set anyway: the path the
# image lays down and the path the process reads are two decisions, and a
# container that 404s everything is how you find out they disagreed.
ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    STATIC_DIR=/app/dist \
    STATIC_PRECOMPRESSED=1 \
    RUST_LOG=info

EXPOSE 8080

ENTRYPOINT ["/app/herbmail-web"]

# Two targets, published as two images with one version:
#   builder  -> ghcr.io/kbve/kbve/base-builder  Rust, Node and pnpm on Debian
#   runtime  -> ghcr.io/kbve/kbve/base-runtime  chiseled Ubuntu, no shell

# ╔═══════════════════════════════════════════════════════════════════╗
# ║  BUILDER TARGET                                                    ║
# ║  Rust + cargo-chef + sccache + mold + brotli/gzip + Node 24        ║
# ╚═══════════════════════════════════════════════════════════════════╝

# No --platform pin, so an arm64 machine builds arm64 without emulation.
# RUST_VERSION below decides the compiler, not this tag: Docker Hub publishes a
# release days after rustup has it.
FROM rust:1.100.0-slim AS builder
ARG DEBIAN_FRONTEND=noninteractive
# Equal to the pin the services build with, or every job downloads that again.
ENV RUST_VERSION=1.101.0

# ── System build dependencies ────────────────────────────────────────
# git, g++ and the desktop headers are for the rust checks, game crates included.
RUN apt-get update && \
    apt-get upgrade -y && \
    apt-get install -y --no-install-recommends \
        pkg-config \
        libssl-dev \
        libpq-dev \
        libjemalloc-dev \
        make \
        protobuf-compiler \
        libprotobuf-dev \
        mold \
        gzip \
        brotli \
        curl \
        ca-certificates \
        git \
        g++ \
        libwayland-dev \
        libxkbcommon-dev \
        libudev-dev \
        libasound2-dev \
        libx11-dev \
        libxcursor-dev \
        libxrandr-dev \
        libxi-dev && \
    rm -rf /var/lib/apt/lists/*

# ── Rust tooling ─────────────────────────────────────────────────────
# TARGETARCH is set by buildkit per target platform (amd64 | arm64). The Rust
# triple is named differently, so map it rather than hardcoding x86_64: an arm64
# build that added the x86_64 target would carry a std it never links and still
# lack its own. cargo-chef/sccache are source installs and arch-agnostic.
ARG TARGETARCH
RUN case "$TARGETARCH" in \
        amd64) rust_target=x86_64-unknown-linux-gnu ;; \
        arm64) rust_target=aarch64-unknown-linux-gnu ;; \
        *) echo "unsupported TARGETARCH=$TARGETARCH" >&2; exit 1 ;; \
    esac && \
    rustup toolchain install "$RUST_VERSION" --profile minimal \
        --component clippy,rustfmt --target "$rust_target" && \
    rustup default "$RUST_VERSION" && \
    cargo install cargo-chef@0.1.78 sccache@0.18.0 --locked

# sccache wraps rustc to cache compilation artifacts across builds.
# Consumers mount --mount=type=cache,target=/usr/local/sccache for persistence.
#
# sccache 0.14.0 hard-aborts with
#   "incremental compilation is prohibited: Unset CARGO_INCREMENTAL to continue"
# whenever CARGO_INCREMENTAL is unset (defaults to 1 for cargo dev profile)
# OR set to anything other than 0. Pin it to 0 here so every consumer of
# this builder image inherits the correct value automatically — otherwise
# `cargo chef cook` panics in `recipe.rs:224` on its first `rustc -vV` probe.
ENV RUSTC_WRAPPER=/usr/local/cargo/bin/sccache
ENV SCCACHE_DIR=/usr/local/sccache
ENV CARGO_INCREMENTAL=0

# ── Node.js + pnpm (for Astro frontend builds) ──────────────────────
# Keep both equal to what the projects pin: corepack refuses any version that
# contradicts packageManager in package.json, so a stale one fails the install.
ARG NODE_VERSION=24
# The exact release, not just the major: the major alone keys the layer, so a
# patch release never reaches a cached build.
ARG NODE_FULL_VERSION=24.22.3
ARG PNPM_VERSION=12.14.0
# `pnpm --version` below puts pnpm's native binary in the image; it is otherwise
# fetched on first use, 56 MB in every job.
# The nodesource repo is set up by hand rather than by piping its setup script
# to bash, so the only thing trusted off the network is a key whose fingerprint
# is pinned here; apt then verifies every package against it.
ARG NODESOURCE_KEY_FPR=6F71F525282841EEDAF851B42F59B5F99B1BE0B4
RUN set -e; \
    apt-get update; \
    apt-get install -y --no-install-recommends gpg; \
    export GNUPGHOME="$(mktemp -d)"; \
    curl -fsSL https://deb.nodesource.com/gpgkey/nodesource-repo.gpg.key -o /tmp/nodesource.asc; \
    fprs="$(gpg --show-keys --with-colons /tmp/nodesource.asc | awk -F: '$1 == "pub" { want = 1; next } want && $1 == "fpr" { print $10; want = 0 }')"; \
    if [ "$fprs" != "$NODESOURCE_KEY_FPR" ]; then \
        echo "nodesource key fingerprint '$fprs' != '$NODESOURCE_KEY_FPR'" >&2; exit 1; \
    fi; \
    mkdir -p /usr/share/keyrings; \
    gpg --dearmor -o /usr/share/keyrings/nodesource.gpg /tmp/nodesource.asc; \
    chmod 644 /usr/share/keyrings/nodesource.gpg; \
    gpgconf --kill all || true; \
    rm -rf "$GNUPGHOME" /tmp/nodesource.asc; \
    apt-get purge -y --auto-remove gpg; \
    printf 'Types: deb\nURIs: https://deb.nodesource.com/node_%s.x\nSuites: nodistro\nComponents: main\nArchitectures: %s\nSigned-By: /usr/share/keyrings/nodesource.gpg\n' \
        "$NODE_VERSION" "$(dpkg --print-architecture)" > /etc/apt/sources.list.d/nodesource.sources; \
    printf 'Package: nodejs\nPin: origin deb.nodesource.com\nPin-Priority: 600\n' > /etc/apt/preferences.d/nodejs; \
    apt-get update; \
    apt-get install -y --no-install-recommends "nodejs=${NODE_FULL_VERSION}-1nodesource1"; \
    rm -rf /var/lib/apt/lists/*; \
    corepack enable && \
    corepack prepare pnpm@${PNPM_VERSION} --activate && \
    pnpm --version

# Prevent Playwright from downloading browsers during pnpm install
ENV PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1

WORKDIR /app

# ╔═══════════════════════════════════════════════════════════════════╗
# ║  RUNTIME TARGET                                                    ║
# ║  Chiseled Ubuntu 24.04 + jemalloc + libpq + CA certs             ║
# ╚═══════════════════════════════════════════════════════════════════╝

# ── Chisel the Ubuntu rootfs ─────────────────────────────────────────
FROM ubuntu:24.04 AS chisel-stage
ARG DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends wget ca-certificates

# chisel ships one release asset per arch, named with Go's GOARCH -- the same
# strings buildkit puts in TARGETARCH (amd64 | arm64), so no mapping is needed
# here as it is for the Rust triple above. `chisel cut` then reads the arch of
# the rootfs it is cutting, so the slices below come out native for each build.
ARG TARGETARCH
ARG CHISEL_VERSION=1.4.1
# Pinned rather than read from the release's .sha384 beside the tarball: a sum
# served by the same host proves only that the two agree. A CHISEL_VERSION bump
# moves these with it.
ARG CHISEL_SHA256_AMD64=a82cbaa4b17af2750d4593312cbdc5afd92573aacefdad08721ccf6a5bdef4f5
ARG CHISEL_SHA256_ARM64=3606a0363ec3ee4f2d5bb5c81ee3892c6b15e8fe776509c012888a33d3953271
RUN case "$TARGETARCH" in \
        amd64) chisel_sha256="$CHISEL_SHA256_AMD64" ;; \
        arm64) chisel_sha256="$CHISEL_SHA256_ARM64" ;; \
        *) echo "unsupported TARGETARCH=$TARGETARCH" >&2; exit 1 ;; \
    esac && \
    wget -q "https://github.com/canonical/chisel/releases/download/v${CHISEL_VERSION}/chisel_v${CHISEL_VERSION}_linux_${TARGETARCH}.tar.gz" -O /tmp/chisel.tar.gz && \
    echo "${chisel_sha256}  /tmp/chisel.tar.gz" | sha256sum -c - && \
    tar -xzf /tmp/chisel.tar.gz -C /usr/local/bin chisel && \
    rm /tmp/chisel.tar.gz

WORKDIR /rootfs
RUN chisel cut --release ubuntu-24.04 --root /rootfs \
        base-files_base \
        base-files_release-info \
        ca-certificates_data \
        libgcc-s1_libs \
        libc6_libs \
        libstdc++6_libs \
        openssl_config && \
    echo 'appuser:x:10001:10001::/nonexistent:/usr/sbin/nologin' >> /rootfs/etc/passwd && \
    echo 'appgroup:x:10001:' >> /rootfs/etc/group && \
    mkdir -p /rootfs/app && chown 10001:10001 /rootfs/app && \
    mkdir -p /rootfs/tmp && chmod 1777 /rootfs/tmp

# ── Extract runtime shared libs (jemalloc + libpq) ──────────────────
FROM ubuntu:24.04 AS libs-stage
ARG DEBIAN_FRONTEND=noninteractive

RUN apt-get update && \
    apt-get install -y --no-install-recommends libjemalloc-dev libpq5 && \
    rm -rf /var/lib/apt/lists/*

# Stage the two runtime libs into one tree the scratch stage can copy without
# knowing the arch. The triple dir is kept, not flattened: glibc's built-in
# search path is per-arch (/usr/lib/<triple>) and a chiseled scratch image has
# no ld.so.conf to add anything, so libpq must sit where its SONAME is looked
# for. jemalloc is found by an explicit LD_PRELOAD instead -- and that path has
# to be arch-independent because the scratch stage below has no shell to derive
# the triple, hence the fixed /libjemalloc.so.2 symlink into the triple dir.
ARG TARGETARCH
RUN set -e; \
    case "$TARGETARCH" in \
        amd64) triple=x86_64-linux-gnu ;; \
        arm64) triple=aarch64-linux-gnu ;; \
        *) echo "unsupported TARGETARCH=$TARGETARCH" >&2; exit 1 ;; \
    esac; \
    mkdir -p "/staged/usr/lib/$triple"; \
    cp -a /usr/lib/$triple/libjemalloc.so.2* "/staged/usr/lib/$triple/"; \
    cp -a /usr/lib/$triple/libpq.so.5* "/staged/usr/lib/$triple/"; \
    ln -s "/usr/lib/$triple/libjemalloc.so.2" /staged/libjemalloc.so.2

# ── Assemble runtime image ──────────────────────────────────────────
FROM scratch AS runtime

COPY --from=chisel-stage /rootfs /
# One arch-blind copy: /staged already carries the triple dir and the stable
# jemalloc symlink, so this line is identical on amd64 and arm64.
COPY --from=libs-stage /staged/ /

ENV LD_PRELOAD=/libjemalloc.so.2
ENV MALLOC_CONF="background_thread:true,dirty_decay_ms:10000,muzzy_decay_ms:10000,lg_tcache_max:32,oversize_threshold:4194304"

WORKDIR /app
USER 10001:10001

# check=skip=FromPlatformFlagConstDisallowed
# reel: the torrent fetch and stream service behind kbve.com/media/reel.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=reel-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=reel-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=reel-sccache \
    --mount=type=cache,target=/app/target,id=reel-target \
    cargo build --release -p reel && \
    strip target/release/reel && \
    cp target/release/reel /app/reel

# Debian rather than base-runtime, which has no ffmpeg; trixie, to match the
# glibc base-builder links against.
FROM --platform=linux/amd64 debian:13.8-slim AS runtime

RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates ffmpeg && \
    rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/reel /usr/local/bin/reel

VOLUME ["/data"]

EXPOSE 8080

ENTRYPOINT ["/usr/local/bin/reel"]

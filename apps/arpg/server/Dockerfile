# arpg-server: the simgrid world behind arpg.kbve.com. Built from the
# workspace root, as the other axum images are.

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app

COPY . .
ENV CARGO_TARGET_DIR=/app/target

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=arpg-server-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=arpg-server-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=arpg-server-sccache \
    --mount=type=cache,target=/app/target,id=arpg-server-target \
    cargo build --release -p arpg-server && \
    strip target/release/arpg-server && \
    cp target/release/arpg-server /app/arpg-server

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/arpg-server /app/arpg-server

ENV ARPG_SERVER_ADDR=0.0.0.0:7979 \
    RUST_LOG=info,arpg_server=debug

EXPOSE 7979 7977/udp

ENTRYPOINT ["/app/arpg-server"]

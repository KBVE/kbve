# syntax=docker/dockerfile:1
# check=skip=FromPlatformFlagConstDisallowed
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS planner
ENV CARGO_INCREMENTAL=0

# The real workspace root, with `members` narrowed to the crates this image builds.
# A hand-written stub root used to be enough, but since #15165 every member inherits
# `rust-version` from `[workspace.package]` and its dependency versions from
# `[workspace.dependencies]`, and a stub has neither — `cargo metadata` then fails
# before a single crate is compiled.
COPY Cargo.toml /tmp/workspace-root.toml
RUN sed -e '/^members = \[/,/^\]/c\members = ["services/metrics", "crates/jedi", "crates/holy", "crates/kbve"]' \
        /tmp/workspace-root.toml > Cargo.toml

# Pin dependency resolution to the committed lockfile — without it cargo-chef
# resolves fresh and can pick an uncompilable pairing (e.g. time/time-macros).
COPY Cargo.lock Cargo.lock

COPY services/metrics/Cargo.toml services/metrics/Cargo.toml
COPY crates/jedi/Cargo.toml crates/jedi/Cargo.toml
COPY crates/holy/Cargo.toml crates/holy/Cargo.toml
COPY crates/kbve-cron/Cargo.toml crates/kbve-cron/Cargo.toml
COPY crates/kbve-proto/Cargo.toml crates/kbve-proto/Cargo.toml
COPY crates/holy-derive/Cargo.toml crates/holy-derive/Cargo.toml
COPY crates/kbve/Cargo.toml crates/kbve/Cargo.toml
COPY crates/bevy_supa/Cargo.toml crates/bevy_supa/Cargo.toml
COPY services/metrics/src/ services/metrics/src/
COPY crates/jedi/src/ crates/jedi/src/
COPY crates/holy/src/ crates/holy/src/
COPY crates/kbve-cron/src/ crates/kbve-cron/src/
COPY crates/kbve-proto/src/ crates/kbve-proto/src/
COPY crates/holy-derive/src/ crates/holy-derive/src/
COPY crates/kbve/src/ crates/kbve/src/
COPY crates/bevy_supa/src/ crates/bevy_supa/src/

RUN cargo chef prepare --recipe-path recipe.json

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS cook
ENV CARGO_INCREMENTAL=0

# The real workspace root, with `members` narrowed to the crates this image builds.
# A hand-written stub root used to be enough, but since #15165 every member inherits
# `rust-version` from `[workspace.package]` and its dependency versions from
# `[workspace.dependencies]`, and a stub has neither — `cargo metadata` then fails
# before a single crate is compiled.
COPY Cargo.toml /tmp/workspace-root.toml
RUN sed -e '/^members = \[/,/^\]/c\members = ["services/metrics", "crates/jedi", "crates/holy", "crates/kbve"]' \
        /tmp/workspace-root.toml > Cargo.toml

COPY Cargo.lock Cargo.lock

COPY services/metrics/Cargo.toml services/metrics/Cargo.toml
COPY crates/jedi/Cargo.toml crates/jedi/Cargo.toml
COPY crates/holy/Cargo.toml crates/holy/Cargo.toml
COPY crates/kbve-cron/Cargo.toml crates/kbve-cron/Cargo.toml
COPY crates/kbve-proto/Cargo.toml crates/kbve-proto/Cargo.toml
COPY crates/holy-derive/Cargo.toml crates/holy-derive/Cargo.toml
COPY crates/kbve/Cargo.toml crates/kbve/Cargo.toml
COPY crates/bevy_supa/Cargo.toml crates/bevy_supa/Cargo.toml

COPY --from=planner /app/recipe.json recipe.json
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=metrics-cargo-registry \
    --mount=type=cache,target=/usr/local/sccache,id=metrics-sccache \
    cargo chef cook --release --recipe-path recipe.json -p met

FROM cook AS builder

COPY services/metrics/Cargo.toml services/metrics/Cargo.toml
COPY crates/jedi/ crates/jedi/
COPY crates/holy/ crates/holy/
COPY crates/kbve-cron/ crates/kbve-cron/
COPY crates/kbve-proto/ crates/kbve-proto/
COPY crates/holy-derive/ crates/holy-derive/
COPY crates/kbve/ crates/kbve/
COPY crates/bevy_supa/ crates/bevy_supa/
COPY services/metrics/src/ services/metrics/src/
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=metrics-cargo-registry \
    --mount=type=cache,target=/usr/local/sccache,id=metrics-sccache \
    touch services/metrics/src/main.rs && \
    cargo build --release -p met && \
    strip target/release/met

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/target/release/met /app/metrics

ENV HTTP_HOST=0.0.0.0
ENV HTTP_PORT=5500
ENV RUST_LOG=met=info,tower_http=info

EXPOSE 5500

ENTRYPOINT ["/app/metrics"]

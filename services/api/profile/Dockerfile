# check=skip=FromPlatformFlagConstDisallowed
# kbve-profile: /@{user} and the /api/v1/{profile,me} routes for kbve.com.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

# The site owns the page's markup. Its build renders docs/askama/ into askama
# templates styled with the site's own bundles, and they are compiled in here in
# place of the committed stubs, so a site release restyles profiles once this
# pin moves.
ARG KBVE_WEB=1.0.475

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/kbve-web:${KBVE_WEB} AS site

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app
# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .
COPY --from=site /app/dist/askama/profile/index.html services/api/profile/templates/askama/profile/index.html
COPY --from=site /app/dist/askama/profile_not_found/index.html services/api/profile/templates/askama/profile_not_found/index.html

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-profile-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-profile-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-profile-sccache \
    --mount=type=cache,target=/app/target,id=kbve-profile-target \
    cargo build --release -p kbve-profile && \
    strip target/release/kbve-profile && \
    cp target/release/kbve-profile /app/kbve-profile

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-profile /app/kbve-profile

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    RUST_LOG=info

EXPOSE 8080

ENTRYPOINT ["/app/kbve-profile"]

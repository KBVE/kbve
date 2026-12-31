# check=skip=FromPlatformFlagConstDisallowed
# kbve-forum: /forum and /api/v1/forum for kbve.com.
# Context is the workspace root, because cargo loads every member's manifest to
# build one of them.

# The site owns the pages' markup. Its build renders docs/askama/ into askama
# templates styled with the site's own bundles, and they are compiled in here in
# place of the committed stubs, so a site release restyles the forum once this
# pin moves. The two row partials have no site version and stay as committed.
ARG KBVE_WEB=1.0.475

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/kbve-web:${KBVE_WEB} AS site

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder

WORKDIR /app
# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/app/target

COPY . .
COPY --from=site /app/dist/askama/forum/compose/index.html services/forum/templates/askama/forum/compose/index.html
COPY --from=site /app/dist/askama/forum/feed/index.html services/forum/templates/askama/forum/feed/index.html
COPY --from=site /app/dist/askama/forum/space_not_found/index.html services/forum/templates/askama/forum/space_not_found/index.html
COPY --from=site /app/dist/askama/forum/tags/index.html services/forum/templates/askama/forum/tags/index.html
COPY --from=site /app/dist/askama/forum/thread/index.html services/forum/templates/askama/forum/thread/index.html

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kbve-forum-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kbve-forum-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=kbve-forum-sccache \
    --mount=type=cache,target=/app/target,id=kbve-forum-target \
    cargo build --release -p kbve-forum && \
    strip target/release/kbve-forum && \
    cp target/release/kbve-forum /app/kbve-forum

FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-runtime:0.2.8 AS runtime

COPY --from=builder --chown=10001:10001 /app/kbve-forum /app/kbve-forum
# A missing or unreadable thread answers with the site's own 404 page.
COPY --from=site --chown=10001:10001 /app/dist/404.html /app/templates/dist/404.html

ENV HTTP_HOST=0.0.0.0 \
    PORT=8080 \
    RUST_LOG=info \
    STATIC_DIR=/app/templates/dist

EXPOSE 8080

ENTRYPOINT ["/app/kbve-forum"]

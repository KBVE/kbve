# syntax=docker/dockerfile:1
# check=skip=FromPlatformFlagConstDisallowed
# The graph builder the CronJob runs: graphify over a fresh clone of main, the
# moon project graph beside it, written to the volume the server reads.
# graph-web, the server that reads what the builder writes, ships in the same
# image so one release moves both.
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS web
WORKDIR /src
# .cargo/config.toml names another folder; the cache mount and the copy use this one.
ENV CARGO_TARGET_DIR=/src/target
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=graph-web-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=graph-web-cargo-git \
    --mount=type=cache,target=/src/target,id=graph-web-target \
    cargo build --release -p graph-web && \
    strip target/release/graph-web && \
    cp target/release/graph-web /graph-web

FROM --platform=linux/amd64 python:3.14.7-slim AS runtime
ARG DEBIAN_FRONTEND=noninteractive

COPY --from=ghcr.io/astral-sh/uv:0.11.29 /uv /usr/local/bin/uv

ARG MOON_VERSION=2.5.4
ARG MOON_SHA256=baa6f0cda8fe9d7513ffebb2908cfd952888c66659b795da02a14ef2156eb5c7
RUN apt-get update \
    && apt-get install -y --no-install-recommends git ca-certificates cloc curl xz-utils \
    && curl -fsSL -o /tmp/moon.tar.xz "https://github.com/moonrepo/moon/releases/download/v${MOON_VERSION}/moon_cli-x86_64-unknown-linux-gnu.tar.xz" \
    && echo "${MOON_SHA256}  /tmp/moon.tar.xz" | sha256sum -c - \
    && tar -xJf /tmp/moon.tar.xz -C /tmp \
    && find /tmp -name moon -type f -perm -u+x -exec mv {} /usr/local/bin/moon \; \
    && apt-get purge -y curl xz-utils && apt-get autoremove -y \
    && rm -rf /var/lib/apt/lists/* /tmp/*

WORKDIR /app
ENV UV_COMPILE_BYTECODE=1 UV_LINK_MODE=copy UV_PYTHON_DOWNLOADS=never
COPY services/graph/pyproject.toml services/graph/uv.lock services/graph/.python-version ./
RUN uv sync --frozen --no-dev --no-install-project
COPY services/graph/kbve_graph/ kbve_graph/
COPY services/graph/graphifyignore services/graph/run.sh ./
RUN uv sync --frozen --no-dev

COPY --from=web /graph-web /app/graph-web

# As in .prototools, which only proto reads: moon fetches its plugins from GitHub releases.
ENV PATH="/app/.venv/bin:$PATH" HOME=/tmp/home MOON_PLUGINS_USE_URL_DIST=true
USER 10001:10001
ENTRYPOINT ["sh", "/app/run.sh"]

# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# kbve/kubectl — Alpine kubectl + Rust CLI for VM lifecycle management.
#
# All-musl build:
#   [A] cargo-chef planner (rust:alpine)
#   [B] cargo-chef cook (cache musl deps)
#   [C] Build kbve-kubectl static musl binary
#   [D] Download kubectl + cmctl static binaries
#   [Z] Alpine runtime with shell, curl, jq, bash, coreutils, openssl, kubectl, kbve-kubectl
#
# Features:
#   - /bin/sh, sleep, sed, grep from Alpine base
#   - bash, GNU coreutils (date -d), openssl for Job scripts
#   - curl, jq via apk
#   - kubectl static binary
#   - cmctl static binary (cert-manager CLI; forced Certificate renewal)
#   - kbve-kubectl: musl-static, no glibc dependency
#   - Non-root user (uid 10001 / appuser)
#
# Build:
#   moon run kbve-kubectl:image
# ============================================================================

# ============================================================================
# [STAGE A] - Cargo Chef Planner
# ============================================================================
FROM --platform=linux/amd64 rust:1.100-alpine3.24 AS planner
ENV CARGO_INCREMENTAL=0
WORKDIR /app

RUN apk add --no-cache musl-dev && \
    cargo install cargo-chef@0.1.78 --locked

COPY services/kubectl/Cargo.workspace.toml Cargo.toml
COPY services/kubectl/Cargo.toml services/kubectl/Cargo.toml

RUN mkdir -p services/kubectl/src && \
    echo "fn main() {}" > services/kubectl/src/main.rs

RUN cargo chef prepare --recipe-path recipe.json

# ============================================================================
# [STAGE B] - Cargo Chef Cook (cache deps)
# ============================================================================
FROM --platform=linux/amd64 rust:1.100-alpine3.24 AS builder-deps
ENV CARGO_INCREMENTAL=0
WORKDIR /app

RUN apk add --no-cache musl-dev && \
    cargo install cargo-chef@0.1.78 --locked

COPY --from=planner /app/recipe.json recipe.json
COPY --from=planner /app/Cargo.toml ./
COPY --from=planner /app/services services

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kubectl-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kubectl-cargo-git \
    cargo chef cook --release --recipe-path recipe.json -p kbve-kubectl

# ============================================================================
# [STAGE C] - Build static musl binary
# ============================================================================
FROM --platform=linux/amd64 rust:1.100-alpine3.24 AS builder
ENV CARGO_INCREMENTAL=0
WORKDIR /app

RUN apk add --no-cache musl-dev

COPY --from=builder-deps /app/target target
COPY --from=builder-deps /usr/local/cargo /usr/local/cargo
COPY --from=planner /app/Cargo.toml ./
COPY services/kubectl services/kubectl

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=kubectl-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=kubectl-cargo-git \
    cargo build --release -p kbve-kubectl && \
    strip target/release/kbve-kubectl

# ============================================================================
# [STAGE D] - Download kubectl static binary
# ============================================================================
FROM --platform=linux/amd64 alpine:3.24 AS tools-dl

RUN apk add --no-cache curl ca-certificates

ARG KUBECTL_VERSION=1.36.6
ARG CMCTL_VERSION=2.5.0
# Pinned rather than fetched beside the binary: a sum served by the same host
# proves only that the two agree. Sources are dl.k8s.io's kubectl.sha256 and
# the cmctl release's checksums.txt; a version bump moves these with it. The
# image is amd64-only, so only the amd64 sums are carried.
ARG KUBECTL_SHA256=29818b6729dc9262b692307470d0558d027725e738be5dd47c760261868a2634
ARG CMCTL_SHA256=60e80ba23d18f35032267fb83ab2e6f4b522edce38889ad61292b45a2e9436df

RUN curl -fSL "https://dl.k8s.io/release/v${KUBECTL_VERSION}/bin/linux/amd64/kubectl" \
        -o /usr/local/bin/kubectl && \
    echo "${KUBECTL_SHA256}  /usr/local/bin/kubectl" | sha256sum -c - && \
    chmod +x /usr/local/bin/kubectl

# cmctl — cert-manager CLI. Static Go binary, so it runs on musl unmodified.
# Needed for `cmctl renew`, which is the only supported way to force a
# Certificate re-issue: cert-manager renews on a timer and does not notice
# when its issuing CA is rotated underneath it, so a cert signed by the old
# CA key stays Ready until its scheduled renewal.
RUN curl -fSL "https://github.com/cert-manager/cmctl/releases/download/v${CMCTL_VERSION}/cmctl_linux_amd64" \
        -o /usr/local/bin/cmctl && \
    echo "${CMCTL_SHA256}  /usr/local/bin/cmctl" | sha256sum -c - && \
    chmod +x /usr/local/bin/cmctl && \
    cmctl --help >/dev/null

# ============================================================================
# [STAGE Z] - Alpine runtime
# ============================================================================
FROM --platform=linux/amd64 alpine:3.24 AS runtime

RUN apk add --no-cache ca-certificates curl jq bash coreutils openssl && \
    addgroup -g 10001 appgroup && \
    adduser -D -u 10001 -G appgroup -s /sbin/nologin appuser && \
    mkdir -p /app /scripts && \
    chown appuser:appgroup /app /scripts

COPY --from=tools-dl /usr/local/bin/kubectl /usr/local/bin/kubectl
COPY --from=tools-dl /usr/local/bin/cmctl /usr/local/bin/cmctl
COPY --from=builder /app/target/release/kbve-kubectl /usr/local/bin/kbve-kubectl

WORKDIR /app
USER appuser:appgroup

ENTRYPOINT ["kbve-kubectl"]

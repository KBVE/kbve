# check=skip=FromPlatformFlagConstDisallowed
# ============================================================================
# firecracker-ctl — Multi-stage Docker build
#
# Builder uses the shared chisel base image:
#   ghcr.io/kbve/kbve/base-builder:0.2.8  (rust 1.101 + cargo-chef + sccache + mold)
# Runtime includes the Firecracker binary + jailer for microVM management.
# ============================================================================

# ============================================================================
# [STAGE A] - Cargo Chef Planner
# ============================================================================
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS planner
ENV CARGO_INCREMENTAL=0

COPY services/firecracker/Cargo.workspace.toml Cargo.toml
COPY services/firecracker/Cargo.toml services/firecracker/Cargo.toml

COPY crates/kbve crates/kbve
COPY crates/bevy_supa crates/bevy_supa
COPY crates/jedi crates/jedi
COPY crates/kbve-proto crates/kbve-proto
COPY crates/holy-derive crates/holy-derive
COPY crates/holy crates/holy

RUN mkdir -p services/firecracker/src && \
    echo "fn main() {}" > services/firecracker/src/main.rs

RUN cargo chef prepare --recipe-path recipe.json

# ============================================================================
# [STAGE B] - Cargo Chef Cook (Cache Dependencies)
# ============================================================================
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder-deps
ENV CARGO_INCREMENTAL=0

COPY --from=planner /app/recipe.json recipe.json
COPY --from=planner /app/Cargo.toml ./
COPY --from=planner /app/services services
COPY --from=planner /app/crates crates

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=firecracker-ctl-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=firecracker-ctl-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=firecracker-ctl-sccache \
    cargo chef cook --release --recipe-path recipe.json -p firecracker-ctl

# ============================================================================
# [STAGE C] - Build Application
# ============================================================================
FROM --platform=linux/amd64 ghcr.io/kbve/kbve/base-builder:0.2.8 AS builder
ENV CARGO_INCREMENTAL=0

COPY --from=builder-deps /app/target target
COPY --from=builder-deps /usr/local/cargo /usr/local/cargo

COPY --from=planner /app/Cargo.toml ./

COPY services/firecracker services/firecracker
COPY crates/kbve crates/kbve
COPY crates/bevy_supa crates/bevy_supa
COPY crates/jedi crates/jedi
COPY crates/kbve-proto crates/kbve-proto
COPY crates/holy-derive crates/holy-derive
COPY crates/holy crates/holy

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=firecracker-ctl-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=firecracker-ctl-cargo-git \
    --mount=type=cache,target=/usr/local/sccache,id=firecracker-ctl-sccache \
    cargo build --release -p firecracker-ctl && \
    strip target/release/firecracker-ctl

# ============================================================================
# [STAGE D] - Download Firecracker Binary
# ============================================================================
FROM --platform=linux/amd64 ubuntu:24.04 AS firecracker-dl
ARG DEBIAN_FRONTEND=noninteractive

RUN apt-get update && \
    apt-get install -y --no-install-recommends curl ca-certificates && \
    rm -rf /var/lib/apt/lists/*

ARG FC_VERSION=1.18.0
# Pinned here rather than fetched from the release's own .sha256.txt: a
# checksum served by the same host as the tarball proves only that the two
# agree. Published at
# https://github.com/firecracker-microvm/firecracker/releases/download/v1.18.0/firecracker-v1.18.0-x86_64.tgz.sha256.txt
ARG FC_SHA256=1ac8eec866dd5eea14efecf6323e22b23eea24054545338a5b34bc5bca6623cd
RUN curl -fSL "https://github.com/firecracker-microvm/firecracker/releases/download/v${FC_VERSION}/firecracker-v${FC_VERSION}-x86_64.tgz" \
    -o /tmp/fc.tgz && \
    echo "${FC_SHA256}  /tmp/fc.tgz" | sha256sum -c - && \
    tar -xzf /tmp/fc.tgz -C /tmp && \
    mv "/tmp/release-v${FC_VERSION}-x86_64/firecracker-v${FC_VERSION}-x86_64" /usr/local/bin/firecracker && \
    mv "/tmp/release-v${FC_VERSION}-x86_64/jailer-v${FC_VERSION}-x86_64" /usr/local/bin/jailer && \
    chmod +x /usr/local/bin/firecracker /usr/local/bin/jailer && \
    rm -rf /tmp/fc.tgz /tmp/release-*

# ============================================================================
# [STAGE Z] - Runtime
# ============================================================================
FROM --platform=linux/amd64 ubuntu:24.04 AS runtime
ARG DEBIAN_FRONTEND=noninteractive

RUN apt-get update && \
    apt-get install -y --no-install-recommends \
        ca-certificates \
        iproute2 \
        iptables \
        libcap2-bin && \
    rm -rf /var/lib/apt/lists/* && \
    groupadd -g 10001 appgroup && \
    useradd -u 10001 -g appgroup -s /bin/false appuser && \
    mkdir -p /var/lib/firecracker/rootfs /var/lib/firecracker/scratch && \
    chown -R 10001:10001 /var/lib/firecracker

COPY --from=builder /app/target/release/firecracker-ctl /usr/local/bin/firecracker-ctl
COPY --from=firecracker-dl /usr/local/bin/firecracker /usr/local/bin/firecracker
COPY --from=firecracker-dl /usr/local/bin/jailer /usr/local/bin/jailer

# Non-root, so the only privilege is what these file capabilities name. The
# jailer needs its three to build a VM's chroot and drops them at exec; without
# SETUID it cannot be asked for a uid other than its own. firecracker-ctl holds
# NET_ADMIN as permitted only, for the ip and iptables children it raises it
# for. setuid bits go because the pod has to allow privilege escalation for
# file capabilities to apply.
RUN setcap cap_mknod,cap_sys_admin,cap_sys_chroot+ep /usr/local/bin/jailer && \
    setcap cap_net_admin+p /usr/local/bin/firecracker-ctl && \
    find / -xdev -type f -perm /6000 -exec chmod ug-s {} +

ENV FC_PORT=9001
ENV FC_ROOTFS_DIR=/var/lib/firecracker/rootfs
ENV RUST_LOG=firecracker_ctl=info,tower_http=info

EXPOSE 9001

USER 10001:10001
ENTRYPOINT ["firecracker-ctl"]

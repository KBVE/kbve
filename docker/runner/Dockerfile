# The self-hosted GitHub runner: it checks out main and hands image builds to a
# remote buildkitd. Checks run on GitHub's own machines, so no toolchain is here.
FROM ghcr.io/actions/actions-runner:2.339.1@sha256:c42d2486c3e48af611257202bf1616cceaa916d5b56d5a1c84a5a138d206e84f

USER root

ARG TARGETARCH
# The daemon's version, so the two agree on the frontend and the cache format.
ARG BUILDKIT_VERSION=0.34.2
ARG BUILDKIT_SHA256_AMD64=b9f18b8e37eb450e9e5df03117045237cdd12d3c4a0034ffeeaa857852a15e13
ARG BUILDKIT_SHA256_ARM64=a4ad483a33b2f1544c5ccce1c5956c559e1a6e84b8bf6cedd847d695885237a3
RUN set -eu; \
    case "$TARGETARCH" in \
        amd64) sha256="$BUILDKIT_SHA256_AMD64" ;; \
        arm64) sha256="$BUILDKIT_SHA256_ARM64" ;; \
        *) echo "unsupported TARGETARCH=$TARGETARCH" >&2; exit 1 ;; \
    esac; \
    curl -fsSL --retry 3 -o /tmp/buildkit.tar.gz \
        "https://github.com/moby/buildkit/releases/download/v${BUILDKIT_VERSION}/buildkit-v${BUILDKIT_VERSION}.linux-${TARGETARCH}.tar.gz"; \
    echo "$sha256  /tmp/buildkit.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/buildkit.tar.gz -C /usr/local bin/buildctl; \
    rm /tmp/buildkit.tar.gz

# The base lets a job become root through sudo and talk to a docker daemon.
RUN gpasswd -d runner sudo; \
    gpasswd -d runner docker; \
    SUDO_FORCE_REMOVE=yes apt-get purge -y sudo; \
    rm -rf /etc/sudoers /etc/sudoers.d

USER runner

LABEL org.opencontainers.image.source="https://github.com/KBVE/kbve" \
      org.opencontainers.image.description="KBVE self-hosted GitHub Actions runner with buildctl"

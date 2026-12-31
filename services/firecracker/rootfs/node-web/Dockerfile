# check=skip=FromPlatformFlagConstDisallowed
# firecracker-node-web: Alpine + Node 24 + a baked fastify stack, as an ext4
# rootfs. The final layer only copies it out: the stage Job runs this image as
# `cp /rootfs.ext4 <dest>` against the firecracker-rootfs PVC.

FROM --platform=linux/amd64 alpine:3.24 AS rootfs-builder

# Pinned so a security release changes this layer's key instead of hiding
# behind a cached one. Alpine's nodejs links the system brotli, so a Brotli
# fix (CVE-2026-111497 was one) lands in brotli-libs, not in nodejs.
ARG NODEJS_VERSION=24.22.3-r0
ARG BROTLI_VERSION=1.2.1-r0

RUN apk add --no-cache e2fsprogs nodejs npm

RUN mkdir -p /rootfs && \
    apk add --root /rootfs --initdb --no-cache \
        --repositories-file /etc/apk/repositories --keys-dir /etc/apk/keys \
        alpine-baselayout busybox musl ca-certificates ca-certificates-bundle iproute2 \
        "nodejs=${NODEJS_VERSION}" "brotli-libs=${BROTLI_VERSION}" npm && \
    mkdir -p /rootfs/dev /rootfs/proc /rootfs/sys /rootfs/tmp /rootfs/run /rootfs/var/log && \
    printf 'nameserver 1.1.1.1\nnameserver 8.8.8.8\n' > /rootfs/etc/resolv.conf

COPY package.json package-lock.json /rootfs/usr/lib/
RUN cd /rootfs/usr/lib && \
    npm ci --omit=dev --ignore-scripts --no-audit --no-fund && \
    rm package.json package-lock.json

COPY --chmod=755 init /rootfs/init

# Fixed rather than shrunk: each VM boots a copy of this image read-write, and
# the free space is where its own installs land.
RUN dd if=/dev/zero of=/rootfs.ext4 bs=1M count=0 seek=224 && \
    mkfs.ext4 -F -d /rootfs /rootfs.ext4

FROM --platform=linux/amd64 busybox:1.38-musl
COPY --from=rootfs-builder /rootfs.ext4 /rootfs.ext4
ENTRYPOINT ["cp"]

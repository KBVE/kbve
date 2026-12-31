# base-builder plus the Godot editor, for CI jobs that run a project headless.
# No export templates: they are 1.3 GB, and no job exports.
FROM ghcr.io/kbve/kbve/base-builder:0.2.8

# Godot runs without it, but logs an error at every start.
RUN apt-get update && \
    apt-get install -y --no-install-recommends libfontconfig1 && \
    rm -rf /var/lib/apt/lists/*

ARG TARGETARCH
ARG GODOT_VERSION=4.8
# From the release's own digests; a GODOT_VERSION bump moves both.
ARG GODOT_SHA256_AMD64=df6cc1aa1dab73ae61bfe9607a4cbcd8e9d8312f1c2792bc7234c2c3bb3b8893
ARG GODOT_SHA256_ARM64=0d9b5588338eec74d190e0b48f2c5667a67dbfc6571be2ef1372a1363fdda8eb
RUN set -e; \
    case "$TARGETARCH" in \
        amd64) arch=x86_64; sha256="$GODOT_SHA256_AMD64" ;; \
        arm64) arch=arm64; sha256="$GODOT_SHA256_ARM64" ;; \
        *) echo "unsupported TARGETARCH=$TARGETARCH" >&2; exit 1 ;; \
    esac; \
    name="Godot_v${GODOT_VERSION}-stable_linux.$arch"; \
    curl -fsSL -o /tmp/godot.zip "https://github.com/godotengine/godot/releases/download/${GODOT_VERSION}-stable/$name.zip"; \
    echo "$sha256  /tmp/godot.zip" | sha256sum -c -; \
    python3 -m zipfile -e /tmp/godot.zip /tmp/godot; \
    install -m 0755 "/tmp/godot/$name" /usr/local/bin/godot; \
    rm -r /tmp/godot /tmp/godot.zip; \
    godot --headless --version

ENV GODOT=/usr/local/bin/godot

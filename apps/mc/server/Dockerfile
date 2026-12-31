# bookworm rather than base-builder: the libraries load into Ubuntu 24.04
# (glibc 2.39), and base-builder links against 2.41.
FROM rust:1.100.0-bookworm@sha256:ade39a710ef85f3506cffcfec3e8a24ba090badef1dff2fb798f71d878833fea AS rust-builder
RUN apt-get update && apt-get install -y --no-install-recommends protobuf-compiler libprotobuf-dev && rm -rf /var/lib/apt/lists/*
WORKDIR /build
# .cargo/config.toml names another folder; the copy below uses this one.
ENV CARGO_TARGET_DIR=/build/target
COPY . .
RUN cargo build --release --locked -p behavior_statetree -p mc_auth && \
    mkdir -p /out && cp target/release/libbehavior_statetree.so target/release/libmc_auth.so /out/

# mods.txt is "sha1 name url", one mod a line.
FROM alpine:3.24 AS mods
RUN apk add --no-cache curl
COPY apps/mc/server/mods.txt /mods.txt
RUN mkdir /mods && while read -r sha name url; do \
        curl -fsSL --retry 5 --retry-delay 2 --retry-all-errors --connect-timeout 30 --max-time 180 -o "/mods/$name" "$url" && \
        echo "$sha  /mods/$name" | sha1sum -c - || exit 1; \
    done < /mods.txt

# The natives are read from ../../target/release by each build.gradle.
FROM --platform=$BUILDPLATFORM gradle:9.4.1-jdk21@sha256:2d34fc215310891039e1b2b7797632de8d59eab54496c134bc2da711ba651c50 AS java-builder
WORKDIR /build
COPY apps/mc/server/behavior_statetree/java/ behavior_statetree/java/
COPY apps/mc/server/mc_auth/java/ mc_auth/java/
COPY apps/mc/server/uplink/ uplink/
COPY apps/mc/server/version.toml version.toml
COPY --from=rust-builder /out/ target/release/
RUN cd behavior_statetree/java && gradle build --no-daemon
RUN cd mc_auth/java && gradle build --no-daemon
RUN cd uplink && gradle build --no-daemon

FROM itzg/minecraft-server:2026.11.1-java25@sha256:0634ff76eee896c7e9760a35117d24fad394857d10bc8c1d9bc7f7ff7deef3c2

ENV TYPE=FABRIC
ENV VERSION=1.21.11
ENV FABRIC_LOADER_VERSION=0.18.6
ENV EULA=TRUE
ENV REMOVE_OLD_MODS=true
ENV MEMORY=3G
ENV ENABLE_RCON=true
ENV RCON_PORT=25575
ENV MOTD="KBVE Minecraft Server"
ENV MAX_PLAYERS=50

COPY apps/mc/server/server-icon.png /usr/local/share/server-icon.png
ENV ICON=/usr/local/share/server-icon.png
ENV OVERRIDE_ICON=TRUE

ENV DIFFICULTY=normal
ENV VIEW_DISTANCE=12
ENV SIMULATION_DISTANCE=8
ENV SPAWN_PROTECTION=0
ENV ONLINE_MODE=true
ENV SERVER_PORT=25565
# Vanilla stops ticking after 60s empty, which kills Velocity's handshakes.
ENV PAUSE_WHEN_EMPTY_SECONDS=0

ENV OPS=b1897cef-8c27-45cb-b7fd-af139291ed6e,7e7b3993-e79a-41a9-9b26-fe90997cc273
ENV EXISTING_OPS_FILE=SYNCHRONIZE

ENV USE_AIKAR_FLAGS=false
ENV JVM_XX_OPTS="-XX:+UseZGC -XX:+ZGenerational -XX:+AlwaysPreTouch -XX:+DisableExplicitGC -XX:+ParallelRefProcEnabled"

COPY --from=mods /mods/ /mods/
COPY --from=java-builder /build/behavior_statetree/java/build/libs/*.jar /mods/
COPY --from=java-builder /build/mc_auth/java/build/libs/*.jar /mods/
COPY --from=java-builder /build/uplink/build/libs/kbve-mc-uplink-*.jar /mods/
COPY apps/mc/server/config/ /config/

COPY --chmod=755 apps/mc/server/scripts/opac-airship-claim-access.sh /usr/local/bin/opac-airship-claim-access.sh
ENTRYPOINT ["/usr/local/bin/opac-airship-claim-access.sh"]

FROM --platform=$BUILDPLATFORM gradle:8.14.3-jdk21@sha256:21bd311ed01360c189b8870c6b6e988199ff10f72d445d02fb39d3cff9da91d7 AS plugin-builder
WORKDIR /build
COPY apps/mc/lobby/plugin/ .
RUN gradle shadowJar --no-daemon --stacktrace

FROM itzg/minecraft-server:2026.11.1-java25@sha256:0634ff76eee896c7e9760a35117d24fad394857d10bc8c1d9bc7f7ff7deef3c2

ENV TYPE=PAPER
ENV VERSION=1.21.11
ENV EULA=TRUE
ENV MEMORY=1G
ENV ENABLE_RCON=true
ENV RCON_PORT=25575
ENV MOTD="KBVE Lobby"
ENV MAX_PLAYERS=50

COPY apps/mc/lobby/server-icon.png /usr/local/share/server-icon.png
ENV ICON=/usr/local/share/server-icon.png
ENV OVERRIDE_ICON=TRUE

ENV DIFFICULTY=peaceful
ENV VIEW_DISTANCE=8
ENV SIMULATION_DISTANCE=4
ENV SPAWN_PROTECTION=16
# Velocity does the Mojang login; a backend must be offline to take its sessions.
ENV ONLINE_MODE=false
ENV SERVER_PORT=25565
# Vanilla stops ticking after 60s empty, which kills Velocity's handshakes.
ENV PAUSE_WHEN_EMPTY_SECONDS=0

ENV LEVEL_TYPE=minecraft:flat
ENV GENERATE_STRUCTURES=false
ENV SPAWN_ANIMALS=false
ENV SPAWN_MONSTERS=false
ENV SPAWN_NPCS=false
ENV ALLOW_NETHER=false
ENV ALLOW_END=false

# EssentialsX has no 1.21.11 build on Modrinth; these pins enable cleanly on it.
ENV MODRINTH_PROJECTS=luckperms,essentialsx:Oa9ZDzZq,essentialsx-spawn:RVbLg2Am,essentialsx-antibuild:gjXSrVNQ,worldedit
ENV LUCKPERMS_MESSAGING_SERVICE=pluginmsg
ENV LUCKPERMS_STORAGE_METHOD=h2

ENV OPS=b1897cef-8c27-45cb-b7fd-af139291ed6e,7e7b3993-e79a-41a9-9b26-fe90997cc273
ENV EXISTING_OPS_FILE=SYNCHRONIZE

ENV USE_AIKAR_FLAGS=false
ENV JVM_XX_OPTS="-XX:+UseZGC -XX:+ZGenerational -XX:+AlwaysPreTouch -XX:+DisableExplicitGC"

COPY apps/mc/lobby/config/ /config/
COPY --from=plugin-builder /build/build/libs/kbve-mc-uplink-*.jar /plugins/kbve-mc-uplink.jar

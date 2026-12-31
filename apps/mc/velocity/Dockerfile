FROM --platform=$BUILDPLATFORM gradle:8.14.3-jdk21@sha256:21bd311ed01360c189b8870c6b6e988199ff10f72d445d02fb39d3cff9da91d7 AS commands-builder
WORKDIR /build
COPY apps/mc/velocity/plugin/ .
RUN gradle shadowJar --no-daemon --stacktrace

FROM --platform=$BUILDPLATFORM gradle:8.14.3-jdk21@sha256:21bd311ed01360c189b8870c6b6e988199ff10f72d445d02fb39d3cff9da91d7 AS relay-builder
WORKDIR /build
COPY apps/mc/velocity/plugin-relay/ .
RUN gradle test shadowJar --no-daemon --stacktrace

# Everything else about the proxy (TYPE, LuckPerms, the relay and control settings) is pod env.
FROM itzg/bungeecord:2026.11.2-java25@sha256:22ef1ffdf59ee18ef5555b828759b58dbf92e3365eac8fa0e257ff3c35c377ee

COPY --from=commands-builder /build/build/libs/kbve-velocity-commands-*.jar /plugins/kbve-velocity-commands.jar
COPY --from=relay-builder /build/build/libs/kbve-mc-relay-*.jar /plugins/kbve-mc-relay.jar

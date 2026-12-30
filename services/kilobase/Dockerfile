# The Postgres major and the base image are build args so that moving majors is
# two values rather than a dozen edits: every dev package, pgrx flag, feature
# name and output path below is derived from PG_MAJOR.
#
# PG18 is not reachable yet, and the reason is only this file's FROM: the
# extensions are all ready -- kilobase declares pg18 features, pg_durable v0.2.8
# declares them, pg_failover_slots added PG18 in v1.2.0 -- but supabase/postgres
# has published no 18 image. Its PG18 pull request (supabase/postgres#2051) is
# open against develop and has not moved since 2026-05-22, and there is no 18
# tag on Docker Hub or in its releases. When there is, this becomes
# PG_MAJOR=18 and a new SUPABASE_BASE.
ARG PG_MAJOR=17
ARG SUPABASE_BASE=supabase/postgres:17.12.0.001@sha256:374df435f973b1d371dbaecb1a69403f4fdbb67238f354be424fe04435a45aee
# The Rust in the build stages is the one rust-toolchain.toml pins, so the
# version moves with that file and the digest with it.
ARG RUST_BASE=rust:1.100.0-bookworm@sha256:ade39a710ef85f3506cffcfec3e8a24ba090badef1dff2fb798f71d878833fea

####################
# Probe: where the base keeps libpq
####################
# pg_failover_slots links against libpq. The base runs postgres under nix's
# glibc, whose loader searches RUNPATH and the store and nothing else -- not
# /usr/lib, not a symlink dropped there, not the pg libdir. So the .so has to
# carry the libpq directory as its RUNPATH, and that directory is a nix store
# path that changes with every base bump. Ask the base rather than write it
# down: this stage records `pg_config --libdir` and the builder reads it.
FROM ${SUPABASE_BASE} AS base-probe
RUN pg_config --libdir > /pg-libdir && test -e "$(cat /pg-libdir)/libpq.so.5"

####################
# Stage 0: Build kilobase extension (pgrx) + pg_failover_slots, against pgdg dev
####################
FROM ${RUST_BASE} AS builder
ARG DEBIAN_FRONTEND=noninteractive
ARG PG_MAJOR
COPY --from=base-probe /pg-libdir /pg-libdir

RUN apt-get update && apt-get install -y --no-install-recommends \
    curl gnupg2 lsb-release ca-certificates git make \
    libclang-dev pkg-config libssl-dev && \
    echo "deb http://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" > /etc/apt/sources.list.d/pgdg.list && \
    curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc -o /tmp/pgdg.asc && \
    pgdg_fpr="$(gpg --show-keys --with-colons /tmp/pgdg.asc | awk -F: '$1 == "pub" { want = 1; next } want && $1 == "fpr" { print $10; want = 0 }')" && \
    { [ "$pgdg_fpr" = B97B0AFCAA1A47F044F244A07FCC7D46ACCC4CF8 ] || { echo "pgdg key fingerprint '$pgdg_fpr' unexpected" >&2; exit 1; }; } && \
    gpg --dearmor -o /etc/apt/trusted.gpg.d/pgdg.gpg /tmp/pgdg.asc && \
    rm /tmp/pgdg.asc && \
    apt-get update && apt-get install -y --no-install-recommends "postgresql-server-dev-${PG_MAJOR}" && \
    rm -rf /var/lib/apt/lists/*

RUN cargo install cargo-pgrx --version "=0.19.2" --locked

RUN cargo pgrx init "--pg${PG_MAJOR}=/usr/bin/pg_config"

WORKDIR /build
COPY . .

RUN cargo pgrx package --pg-config /usr/bin/pg_config --features "pg${PG_MAJOR}" && \
    echo "=== kilobase build passed ==="

# pg_failover_slots: vanilla supabase does NOT ship it, but it is in our
# shared_preload_libraries (HA logical-slot failover) so the image must carry
# the .so. v1.2.0 is the release that added PostgreSQL 18, so it is also what a
# major bump needs.
ARG PG_FAILOVER_SLOTS_VERSION=v1.2.0
ARG PG_FAILOVER_SLOTS_COMMIT=4b26677d39d933ce35f9ba658515eff9c174ae84
# SHLIB_LINK on the command line replaces the Makefile's `SHLIB_LINK += $(libpq)`
# outright, so $(libpq) is restated here or the link loses libpq entirely.
RUN git clone --depth 1 --branch "${PG_FAILOVER_SLOTS_VERSION}" \
        https://github.com/EnterpriseDB/pg_failover_slots.git /pgfs && \
    test "$(git -C /pgfs rev-parse HEAD)" = "${PG_FAILOVER_SLOTS_COMMIT}" && \
    make -C /pgfs PG_CONFIG=/usr/bin/pg_config SHLIB_LINK='$(libpq) -Wl,-rpath,'"$(cat /pg-libdir)" && \
    make -C /pgfs install PG_CONFIG=/usr/bin/pg_config && \
    mkdir -p /pgfs-dist && \
    cp "$(/usr/bin/pg_config --pkglibdir)/pg_failover_slots.so" /pgfs-dist/ && \
    (cp "$(/usr/bin/pg_config --sharedir)/extension/"pg_failover_slots* /pgfs-dist/ 2>/dev/null || true) && \
    echo "=== pg_failover_slots build passed ===" && ls -la /pgfs-dist

# pg_cron: only the library replaces the base's 1.6.4, which can miss a change
# to cron.job in a large commit; 1.6.8 is the first that does not. The base's
# control and SQL files stay: upstream changed no SQL between the two. Drop
# this once the base ships 1.6.8. Linked to libpq like pg_failover_slots.
ARG PG_CRON_VERSION=v1.6.8
ARG PG_CRON_COMMIT=5cedfa472ccc83567aa23ec645925ed8489a7797
RUN git clone --depth 1 --branch "${PG_CRON_VERSION}" \
        https://github.com/citusdata/pg_cron.git /pgcron && \
    test "$(git -C /pgcron rev-parse HEAD)" = "${PG_CRON_COMMIT}" && \
    make -C /pgcron PG_CONFIG=/usr/bin/pg_config SHLIB_LINK='$(libpq) -Wl,-rpath,'"$(cat /pg-libdir)" && \
    mkdir -p /pgcron-dist && \
    cp /pgcron/pg_cron.so /pgcron-dist/ && \
    echo "=== pg_cron build passed ==="

# pg_durable supplies the durable-execution runtime kilobase schedules against.
# It is built from upstream unmodified, at its own pinned pgrx (0.16.1, not the
# 0.19.2 kilobase uses) in its own cargo root, so the two never share a lock or
# a feature graph. v0.2.8 still pins 0.16.1, so the cargo-pgrx install below
# tracks it rather than this crate. That isolation is the point: pulling its dependency tree
# (duroxide, sqlx, reqwest, tokio) into the workspace would unify features
# across every other crate that resolves the same versions.
#
# No http-allow-* feature is enabled. Those are compile-time only, and the only
# one that would permit arbitrary domains is `http-allow-all`, which upstream
# documents as disabling SSRF protection entirely — including the loopback and
# link-local guards that keep df.http away from cloud metadata and in-cluster
# services. df.http is therefore unavailable; enabling it should come with an
# egress policy, not on its own.
FROM ${RUST_BASE} AS pgdurable
ARG DEBIAN_FRONTEND=noninteractive
ARG PG_MAJOR

ARG PG_DURABLE_VERSION=v0.2.8
ARG PG_DURABLE_COMMIT=5bbbe46216f9cf1a20a4a14fd16eb9a5b8723656

RUN apt-get update && apt-get install -y --no-install-recommends \
    curl gnupg2 lsb-release ca-certificates git \
    libclang-dev clang pkg-config libssl-dev && \
    echo "deb http://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" > /etc/apt/sources.list.d/pgdg.list && \
    curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc -o /tmp/pgdg.asc && \
    pgdg_fpr="$(gpg --show-keys --with-colons /tmp/pgdg.asc | awk -F: '$1 == "pub" { want = 1; next } want && $1 == "fpr" { print $10; want = 0 }')" && \
    { [ "$pgdg_fpr" = B97B0AFCAA1A47F044F244A07FCC7D46ACCC4CF8 ] || { echo "pgdg key fingerprint '$pgdg_fpr' unexpected" >&2; exit 1; }; } && \
    gpg --dearmor -o /etc/apt/trusted.gpg.d/pgdg.gpg /tmp/pgdg.asc && \
    rm /tmp/pgdg.asc && \
    apt-get update && apt-get install -y --no-install-recommends "postgresql-server-dev-${PG_MAJOR}" && \
    rm -rf /var/lib/apt/lists/*

RUN cargo install cargo-pgrx --version "=0.16.1" --locked

RUN cargo pgrx init "--pg${PG_MAJOR}=/usr/bin/pg_config"

RUN git clone --depth 1 --branch "${PG_DURABLE_VERSION}" \
        https://github.com/microsoft/pg_durable.git /pgdurable && \
    test "$(git -C /pgdurable rev-parse HEAD)" = "${PG_DURABLE_COMMIT}"

WORKDIR /pgdurable

RUN cargo pgrx package --pg-config /usr/bin/pg_config && \
    mkdir -p /pgdurable-dist && \
    cp "target/release/pg_durable-pg${PG_MAJOR}/usr/lib/postgresql/${PG_MAJOR}/lib/pg_durable.so" /pgdurable-dist/ && \
    cp "target/release/pg_durable-pg${PG_MAJOR}/usr/share/postgresql/${PG_MAJOR}/extension/"pg_durable* /pgdurable-dist/ && \
    cp LICENSE.txt /pgdurable-dist/LICENSE-pg_durable.txt && \
    echo "=== pg_durable build passed ===" && ls -la /pgdurable-dist

# VectorChord indexes pgvector's types (`requires = 'vector'`, which the base
# already ships), so it adds index methods rather than replacing the extension.
# Its own pgrx (0.17.0) and cargo root, for the same reason as pg_durable. The
# xtask build emits pkglibdir/ and sharedir/ trees, upgrade scripts included,
# and SIMD is picked at runtime, so one build serves any amd64 node.
# Dual-licensed AGPLv3 / ELv2; it ships unmodified.
FROM ${RUST_BASE} AS vchord
ARG DEBIAN_FRONTEND=noninteractive
ARG PG_MAJOR

ARG VCHORD_VERSION=1.1.1
ARG VCHORD_COMMIT=f9b5e234c44cee69b266b8431f92b7deed4e99d3

RUN apt-get update && apt-get install -y --no-install-recommends \
    curl gnupg2 lsb-release ca-certificates git make \
    libclang-dev clang-19 pkg-config && \
    echo "deb http://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" > /etc/apt/sources.list.d/pgdg.list && \
    curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc -o /tmp/pgdg.asc && \
    pgdg_fpr="$(gpg --show-keys --with-colons /tmp/pgdg.asc | awk -F: '$1 == "pub" { want = 1; next } want && $1 == "fpr" { print $10; want = 0 }')" && \
    { [ "$pgdg_fpr" = B97B0AFCAA1A47F044F244A07FCC7D46ACCC4CF8 ] || { echo "pgdg key fingerprint '$pgdg_fpr' unexpected" >&2; exit 1; }; } && \
    gpg --dearmor -o /etc/apt/trusted.gpg.d/pgdg.gpg /tmp/pgdg.asc && \
    rm /tmp/pgdg.asc && \
    apt-get update && apt-get install -y --no-install-recommends "postgresql-server-dev-${PG_MAJOR}" && \
    rm -rf /var/lib/apt/lists/*

RUN git clone --depth 1 --branch "${VCHORD_VERSION}" \
        https://github.com/supervc-stack/VectorChord.git /vchord && \
    test "$(git -C /vchord rev-parse HEAD)" = "${VCHORD_COMMIT}"

WORKDIR /vchord

# The simd shim's AVX512-FP16 kernels refuse anything older than clang 16, and
# bookworm's default clang is 14.
RUN grep -q "default_version = '${VCHORD_VERSION}'" vchord.control && \
    CC=clang-19 PG_CONFIG=/usr/bin/pg_config make build && \
    mkdir -p /vchord-dist && \
    cp -r build/pkglibdir build/sharedir /vchord-dist/ && \
    cp LICENSE /vchord-dist/LICENSE-vchord.txt && \
    echo "=== vchord build passed ===" && find /vchord-dist -type f | head -20

####################
# Stage 1: Final image = Supabase base (alpine+nix) with our extensions installed
####################
FROM ${SUPABASE_BASE}
ARG PG_MAJOR

# The ids CNPG runs postgres as. spec.postgresUID/postgresGID on the cluster are
# 101/102, they are immutable once a cluster exists, and every pod runs with
# runAsUser 101 / fsGroup 102 against a PGDATA volume owned that way.
#
# supabase/postgres moved its users down by one between 17.4.1.069 and
# 17.6.1.173: postgres went 101:102 -> 100:101 and wal-g went 102:103 ->
# 101:102. Left alone, the new image's postgres would run as uid 100 against a
# data directory owned by 101 and fail at startup with a wrong-ownership FATAL,
# and the only way past that would be a new cluster and a data migration.
# Putting both users back where the 17.4 base had them keeps this an in-place
# rolling image update, which is what CNPG knows how to do.
ARG POSTGRES_UID=101
ARG POSTGRES_GID=102

USER root

RUN set -eux; \
    # wal-g holds the ids postgres needs; move it off first. Refuse rather than
    # guess if a future base has put something else on the ids it is moving to.
    if [ "$(id -u postgres)" != "${POSTGRES_UID}" ]; then \
        ! getent passwd 102 >/dev/null; ! getent group 103 >/dev/null; \
        groupmod -g 103 wal-g; usermod -u 102 -g 103 wal-g; \
        chown -Rh wal-g:wal-g /home/wal-g; \
        OLD_UID="$(id -u postgres)"; OLD_GID="$(id -g postgres)"; \
        groupmod -g "${POSTGRES_GID}" postgres; \
        usermod -u "${POSTGRES_UID}" -g "${POSTGRES_GID}" postgres; \
        find / -xdev \( -user "${OLD_UID}" -o -group "${OLD_GID}" \) -exec chown -h "${POSTGRES_UID}:${POSTGRES_GID}" {} +; \
    fi; \
    test "$(id -u postgres):$(id -g postgres)" = "${POSTGRES_UID}:${POSTGRES_GID}"; \
    test -z "$(find / -xdev \( -user 100 -o -group 101 \) 2>/dev/null | head -1)"

COPY --from=builder /build/target/release/kilobase-pg${PG_MAJOR} /kilobase-dist
COPY --from=builder /pgfs-dist /pgfs-dist
COPY --from=builder /pgcron-dist /pgcron-dist
COPY --from=pgdurable /pgdurable-dist /pgdurable-dist
COPY --from=vchord /vchord-dist /vchord-dist

RUN set -eux; \
    MERGED_LIB="$(dirname "$(dirname "$(readlink -f "$(command -v pg_config)")")")/lib"; \
    PROFILE_LIB="$(readlink -f "$(dirname "$(dirname "$(pg_config --sharedir)")")/lib")"; \
    EXTDIR="$(readlink -f "$(pg_config --sharedir)/extension")"; \
    KILO_SO="$(find /kilobase-dist -name 'kilobase.so' | head -1)"; \
    KILO_CTRL="$(find /kilobase-dist -name 'kilobase.control' | head -1)"; \
    PGFS_SO="$(find /pgfs-dist -name 'pg_failover_slots.so' | head -1)"; \
    PGD_SO="$(find /pgdurable-dist -name 'pg_durable.so' | head -1)"; \
    for D in "$MERGED_LIB" "$PROFILE_LIB"; do \
        test -e "$D/plpgsql.so" || continue; \
        chmod u+w "$D"; \
        cp "$KILO_SO" "$D/"; chmod 755 "$D/kilobase.so"; \
        cp "$PGFS_SO" "$D/"; chmod 755 "$D/pg_failover_slots.so"; \
        cp "$PGD_SO" "$D/"; chmod 755 "$D/pg_durable.so"; \
        rm "$D/pg_cron.so"; cp /pgcron-dist/pg_cron.so "$D/"; chmod 755 "$D/pg_cron.so"; \
        cp /vchord-dist/pkglibdir/vchord.so "$D/"; chmod 755 "$D/vchord.so"; \
    done; \
    chmod u+w "$EXTDIR"; \
    cp "$KILO_CTRL" "$EXTDIR/"; \
    find /kilobase-dist -name 'kilobase*.sql' -exec cp {} "$EXTDIR/" \; ; \
    find /pgfs-dist \( -name 'pg_failover_slots*.control' -o -name 'pg_failover_slots*.sql' \) -exec cp {} "$EXTDIR/" \; ; \
    find /pgdurable-dist \( -name 'pg_durable*.control' -o -name 'pg_durable*.sql' \) -exec cp {} "$EXTDIR/" \; ; \
    cp /vchord-dist/sharedir/extension/vchord* "$EXTDIR/"; \
    rm -rf /kilobase-dist /pgfs-dist /pgcron-dist /pgdurable-dist /vchord-dist; \
    echo "=== Final verification ==="; \
    pg_config --version; \
    ls -la "$MERGED_LIB" | grep -E 'kilobase|failover|cron|durable|vchord'; \
    test -e "$EXTDIR/vchord.control"

USER postgres

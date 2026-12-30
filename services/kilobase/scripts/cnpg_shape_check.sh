#!/usr/bin/env bash
#
# cnpg_shape_check.sh — start the built image the way CNPG does, not the way
# docker-compose does, and prove it comes up.
#
# The compose harness runs the supabase entrypoint as root with a writable
# root filesystem and its own preload list. The cluster does none of that: the
# instance manager execs `postgres` directly as uid 101 / gid 102, with a
# read-only root, against a PGDATA volume that already belongs to 101:102, and
# with the shared_preload_libraries from kube/kilobase/manifests. Two defects
# passed the compose harness and would have failed the cluster at startup --
# a postgres uid that no longer matched the volume, and a pg_failover_slots.so
# that could not find libpq -- and this is the check that caught both.
#
# Authentication is CNPG's: its `local all all peer map=local` comes first, so a
# socket connection is only who the `local` ident map says. pg_durable's pools
# connect that way as worker_role -- over the socket, because CNPG sets PGHOST
# to it -- and under a bare `initdb --auth=trust` with no PGHOST they went over
# TCP, passed here, and failed peer auth in the cluster.
#
# Asserts:
#   - postgres runs as POSTGRES_UID:POSTGRES_GID
#   - every library in the production preload list loads
#   - pg_cron is the 1.6.8 build and not the base's 1.6.4
#   - CREATE EXTENSION kilobase CASCADE succeeds
#   - pg_durable's runtime accepts a workflow, its worker running as
#     supabase_admin as the cluster's does
#   - vchord's index methods build and answer nearest-neighbour queries
#   - PGDATA is still owned by the uid postgres runs as
set -euo pipefail

IMAGE="${KILOBASE_IMAGE:-kbve/kilobase:local}"
UID_="${POSTGRES_UID:-101}"
GID_="${POSTGRES_GID:-102}"
# The cluster's list, kube/kilobase/manifests/postgres-cluster.yaml.
PRELOAD="pg_stat_statements,pg_stat_monitor,pgaudit,plpgsql,plpgsql_check,pg_cron,pg_net,auto_explain,pg_tle,supautils,pgsodium,supabase_vault,plan_filter,kilobase,pg_failover_slots,pg_durable,vchord"
NAME="kilobase-cnpg-shape-$$"

fail=0
pass() { echo "  PASS $*"; }
bad()  { echo "  FAIL $*"; fail=1; }
cleanup() { docker rm -f "$NAME" >/dev/null 2>&1 || true; docker volume rm -f "$NAME" >/dev/null 2>&1 || true; }
trap cleanup EXIT

docker volume create "$NAME" >/dev/null
# A PVC arrives already owned by the cluster's postgres ids; do the same here.
docker run --rm --user 0:0 -v "$NAME:/pgdata" --entrypoint sh "$IMAGE" -c "chown $UID_:$GID_ /pgdata && chmod 700 /pgdata"

# pgsodium execs a key script at startup. The cluster projects one in from a
# Secret; this supplies a throwaway key, byte-for-byte the way the image's own
# script emits it -- no trailing newline, or pgsodium rejects it.
KEY="$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')"

docker run -d --name "$NAME" \
    --user "$UID_:$GID_" --group-add "$GID_" \
    --read-only \
    --tmpfs "/run/postgresql:uid=$UID_,gid=$GID_" \
    --tmpfs "/tmp:exec,uid=$UID_,gid=$GID_" \
    -v "$NAME:/pgdata" -e PGDATA=/pgdata -e PGHOST=/run/postgresql -e KEY="$KEY" -e PRELOAD="$PRELOAD" \
    --entrypoint sh "$IMAGE" -c '
        printf "#!/bin/bash\nprintf %%s %s\n" "$KEY" > /tmp/getkey.sh; chmod 700 /tmp/getkey.sh
        initdb -D /pgdata --auth=trust >/dev/null 2>&1
        printf "local all all peer map=local\nhost all all 127.0.0.1/32 trust\n" > /pgdata/pg_hba.conf
        printf "local postgres postgres\nlocal postgres supabase_admin\n" > /pgdata/pg_ident.conf
        exec postgres -D /pgdata -c listen_addresses=127.0.0.1 -c unix_socket_directories=/run/postgresql \
            -c shared_preload_libraries="$PRELOAD" \
            -c pgsodium.getkey_script=/tmp/getkey.sh -c vault.getkey_script=/tmp/getkey.sh \
            -c pg_durable.enable_superuser_instances=on -c pg_durable.worker_role=supabase_admin' >/dev/null

sql() { docker exec "$NAME" psql -h 127.0.0.1 -U postgres -d postgres -tAc "$1"; }

ready=0
for _ in $(seq 1 45); do sql 'SELECT 1' >/dev/null 2>&1 && { ready=1; break; }; sleep 2; done
if [ "$ready" != 1 ]; then
    echo "server never became ready; last log lines:"
    docker logs "$NAME" 2>&1 | grep -E "FATAL|PANIC|could not" | tail -5
    exit 1
fi

echo "== [1] identity =="
got="$(docker exec "$NAME" sh -c 'echo "$(id -u):$(id -g)"')"
[ "$got" = "$UID_:$GID_" ] && pass "postgres runs as $got" || bad "postgres runs as $got, cluster expects $UID_:$GID_"

echo "== [2] production preload list loads =="
loaded="$(sql 'SHOW shared_preload_libraries' | tr -d ' ')"
[ "$loaded" = "$PRELOAD" ] && pass "all $(echo "$PRELOAD" | tr ',' '\n' | wc -l | tr -d ' ') libraries preloaded" || bad "preload mismatch: $loaded"
n="$(sql "SELECT count(*) FROM pg_settings WHERE name LIKE 'pg_failover_slots.%'" | tr -d ' ')"
[ "${n:-0}" -gt 0 ] && pass "pg_failover_slots registered its GUCs" || bad "pg_failover_slots did not register GUCs (did it load?)"
# extversion says 1.6.4 either way; this setting is new in the 1.6.8 library.
n="$(sql "SELECT count(*) FROM pg_settings WHERE name = 'cron.match_dom_and_dow'" | tr -d ' ')"
[ "$n" = 1 ] && pass "pg_cron is 1.6.8 or newer" || bad "pg_cron is older than 1.6.8 and can miss a change to cron.job"

echo "== [3] extension =="
# The cluster runs the durable worker as supabase_admin. A bare initdb has
# none of supabase's roles, so it is made here, superuser as in production,
# before the extension: the worker starts only once CREATE EXTENSION is seen.
sql 'CREATE ROLE supabase_admin SUPERUSER LOGIN' >/dev/null
if sql 'CREATE EXTENSION IF NOT EXISTS kilobase CASCADE' >/dev/null 2>&1; then
    pass "kilobase $(sql "SELECT extversion FROM pg_extension WHERE extname='kilobase'" | tr -d ' ') with pg_durable $(sql "SELECT extversion FROM pg_extension WHERE extname='pg_durable'" | tr -d ' ')"
else
    bad "CREATE EXTENSION kilobase CASCADE failed"
fi

echo "== [4] durable runtime =="
id=""
# The worker initialises duroxide only after it sees CREATE EXTENSION, so the
# first attempts are refused; `|| true` keeps set -e from treating that as the
# script failing rather than the runtime not being ready yet.
for _ in $(seq 1 30); do id="$(sql "SELECT df.start('SELECT 1', 'cnpg-shape')" 2>/dev/null | tr -d ' ' || true)"; [ -n "$id" ] && break; sleep 3; done
[ -n "$id" ] && pass "df.start accepted $id" || bad "df.start never accepted a workflow"
who="$(sql "SELECT string_agg(DISTINCT usename, ',') FROM pg_stat_activity WHERE backend_type ILIKE '%durable%' OR application_name ILIKE '%durable%'" | tr -d ' ')"
[ "$who" = "supabase_admin" ] && pass "durable worker runs as $who" || bad "durable worker runs as '${who:-nobody}', expected supabase_admin"

echo "== [5] vchord =="
if sql 'CREATE EXTENSION IF NOT EXISTS vchord CASCADE' >/dev/null 2>&1; then
    pass "vchord $(sql "SELECT extversion FROM pg_extension WHERE extname='vchord'" | tr -d ' ') on vector $(sql "SELECT extversion FROM pg_extension WHERE extname='vector'" | tr -d ' ')"
else
    bad "CREATE EXTENSION vchord CASCADE failed"
fi
sql "CREATE TABLE vchord_shape (id int, v vector(3)); INSERT INTO vchord_shape SELECT i, ARRAY[i, i, i]::real[]::vector FROM generate_series(1, 200) i" >/dev/null || bad "vector table could not be made"
# A planner that can still seq-scan proves nothing about the index, and on 200
# rows it would; the plan is checked as well as the order.
for am in vchordrq vchordg; do
    sql "CREATE INDEX vchord_shape_$am ON vchord_shape USING $am (v vector_l2_ops)" >/dev/null 2>&1 || { bad "$am index build failed"; continue; }
    q="SET enable_seqscan = off; SET enable_bitmapscan = off; SET enable_indexscan = on;"
    plan="$(sql "$q EXPLAIN SELECT id FROM vchord_shape ORDER BY v <-> '[50,50,50]' LIMIT 3" | grep -o "vchord_shape_[a-z]*" | head -1 || true)"
    near="$(sql "$q SELECT string_agg(id::text, ',') FROM (SELECT id FROM vchord_shape ORDER BY v <-> '[50,50,50]' LIMIT 3) t" | tail -n 1 || true)"
    case "$near" in
        50,49,51 | 50,51,49) [ "$plan" = "vchord_shape_$am" ] && pass "$am answers by index: $near" || bad "$am gave $near but the plan used '${plan:-no index}'" ;;
        *) bad "$am nearest to 50 were '${near:-none}'" ;;
    esac
    sql "DROP INDEX vchord_shape_$am" >/dev/null || true
done

echo "== [6] data directory ownership =="
own="$(docker exec "$NAME" sh -c 'ls -ldn /pgdata/PG_VERSION' | awk '{print $3":"$4}')"
[ "$own" = "$UID_:$GID_" ] && pass "PGDATA owned by $own" || bad "PGDATA owned by $own"

echo
[ "$fail" = 0 ] && echo "CNPG SHAPE PASS" || echo "CNPG SHAPE FAIL"
exit "$fail"

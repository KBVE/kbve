#!/usr/bin/env bash
set -euo pipefail

COMPOSE="docker compose -f docker-compose.e2e.yml"
SVC=kilobase-e2e
DB=postgres
ADMIN=supabase_admin
WORKER='Smart Matview Refresher'
PARITY_EXTS="pgsodium supabase_vault wrappers pg_graphql pg_cron pg_net pgaudit pg_stat_statements vector vchord postgis pgmq pg_tle"

fail=0
pass() { echo "  PASS $*"; }
bad()  { echo "  FAIL $*"; fail=1; }
sql()  { $COMPOSE exec -T "$SVC" psql -U "$ADMIN" -d "$DB" -tAc "$1"; }

cleanup() { $COMPOSE down -v --remove-orphans >/dev/null 2>&1 || true; }
trap cleanup EXIT

# Gate on a real admin connection: supabase runs a temp init server (roles +
# migrations) then bounces to the real one, so pg_isready alone races.
wait_db() {
    for _ in $(seq 1 60); do
        if $COMPOSE exec -T "$SVC" pg_isready -q -h 127.0.0.1 >/dev/null 2>&1 &&
            $COMPOSE exec -T "$SVC" psql -U "$ADMIN" -d "$DB" -tAc "SELECT 1" >/dev/null 2>&1; then return 0; fi
        sleep 2
    done
    return 1
}

echo "== build + boot =="
$COMPOSE down -v --remove-orphans >/dev/null 2>&1 || true
# An image named by the caller is tested as it is.
if [ -n "${KILOBASE_IMAGE:-}" ]; then $COMPOSE up -d --no-build; else $COMPOSE up -d --build; fi

echo "== wait for ready =="
wait_db || { echo "server never ready"; $COMPOSE logs --tail=40 "$SVC"; exit 1; }

echo "== [1] kilobase preloaded =="
if sql "SHOW shared_preload_libraries;" | grep -q kilobase; then pass "shared_preload_libraries has kilobase"; else bad "kilobase not preloaded"; fi

# CASCADE because kilobase.control declares `requires = pg_durable`, and the
# dependency is not created by anything else in this image.
echo "== [2] CREATE EXTENSION kilobase =="
if sql "CREATE EXTENSION IF NOT EXISTS kilobase CASCADE;" >/dev/null && [ "$(sql "SELECT 1 FROM pg_extension WHERE extname='kilobase';")" = "1" ]; then
    pass "extension installed"
else
    bad "CREATE EXTENSION kilobase failed"
fi

echo "== restart so the worker boots with its schema present (models prod) =="
$COMPOSE restart "$SVC" >/dev/null 2>&1
wait_db || { echo "server never ready after restart"; exit 1; }

echo "== [3] C function runtime load =="
if sql "SELECT kilobase_health_check();" >/dev/null 2>&1; then pass "kilobase_health_check() callable"; else bad "health_check call failed (.so load)"; fi

echo "== [4] background worker alive (LISTEN-crash regression guard) =="
sleep 6
n1=$(sql "SELECT count(*) FROM pg_stat_activity WHERE backend_type = '$WORKER';")
sleep 8
n2=$(sql "SELECT count(*) FROM pg_stat_activity WHERE backend_type = '$WORKER';")
if [ "$n1" = "1" ] && [ "$n2" = "1" ]; then
    pass "worker running and stable (no exit-1 crash loop)"
else
    bad "worker not stable (count $n1 -> $n2); check for 'cannot execute LISTEN'"
    $COMPOSE logs "$SVC" 2>&1 | grep -iE "matview|listen|exit code" | tail -10 || true
fi

echo "== [5] supabase extension parity =="
for e in $PARITY_EXTS; do
    if [ "$(sql "SELECT 1 FROM pg_available_extensions WHERE name='$e';")" = "1" ]; then
        pass "available: $e"
    else
        bad "missing extension: $e"
    fi
done

echo "== [6] pg_durable runtime executes a workflow =="
# The worker polls for CREATE EXTENSION and only then initialises duroxide, so
# df.start is rejected with "background worker not yet initialized" for the
# first half-minute of a fresh container. Wait for the runtime rather than
# asserting against a race.
durable_id=""
for _ in $(seq 1 30); do
    durable_id="$(sql "SELECT df.start('SELECT 1', 'e2e:trivial');" 2>/dev/null | tr -d ' \r')"
    [ -n "$durable_id" ] && break
    sleep 3
done
if [ -z "$durable_id" ]; then
    bad "df.start never accepted a workflow (runtime not initialised)"
    $COMPOSE logs "$SVC" 2>&1 | grep -i durable | tail -10 || true
else
    status=""
    for _ in $(seq 1 20); do
        status="$(sql "SELECT status FROM df.instances WHERE id = '$durable_id';" | tr -d ' \r')"
        [ "$status" = "completed" ] && break
        sleep 2
    done
    if [ "$status" = "completed" ]; then
        pass "durable workflow $durable_id completed"
    else
        bad "durable workflow $durable_id stuck at '${status:-<none>}'"
    fi
fi

echo "== [7] kilobase schedules and cancels through pg_durable =="
sql "CREATE TABLE IF NOT EXISTS e2e_src(id int);" >/dev/null
sql "CREATE MATERIALIZED VIEW IF NOT EXISTS e2e_mv AS SELECT count(*) AS n FROM e2e_src;" >/dev/null
sql "SELECT register_matview_refresh('public', 'e2e_mv', 300);" >/dev/null
sched="$(sql "SELECT kilobase_schedule_matview('public', 'e2e_mv', '* * * * *');" | tr -d ' \r')"
sched_status="$(sql "SELECT kilobase_durable_status('public', 'e2e_mv');" | tr -d ' \r')"
case "$sched_status" in
    pending | running) pass "scheduled $sched ($sched_status)" ;;
    *) bad "schedule returned status '${sched_status:-<none>}'" ;;
esac

sql "SELECT kilobase_unschedule_matview('public', 'e2e_mv');" >/dev/null
cancelled="$(sql "SELECT kilobase_durable_status('public', 'e2e_mv');" | tr -d ' \r')"
if [ "$cancelled" = "cancelled" ]; then
    pass "unschedule cancelled the instance"
else
    bad "unschedule left status '${cancelled:-<none>}'"
fi

# supabase_admin's default privileges in public grant anon and authenticated
# everything it creates, and PostgREST serves public with the anon key.
echo "== [8] nothing kilobase made is open to the anon key =="
open_rels="$(sql "SELECT count(*) FROM pg_depend d
    JOIN pg_extension e ON e.oid = d.refobjid AND e.extname = 'kilobase'
    JOIN pg_class c ON c.oid = d.objid
   WHERE d.classid = 'pg_class'::regclass AND d.deptype = 'e' AND c.relkind IN ('r','S','v','m')
     AND (CASE WHEN c.relkind = 'S'
               THEN has_sequence_privilege('anon', c.oid, 'USAGE') OR has_sequence_privilege('authenticated', c.oid, 'USAGE')
               ELSE has_table_privilege('anon', c.oid, 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE')
                 OR has_table_privilege('authenticated', c.oid, 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE') END
          OR (c.relkind = 'r' AND NOT c.relrowsecurity));" | tr -d ' \r')"
open_fns="$(sql "SELECT count(*) FROM pg_depend d
    JOIN pg_extension e ON e.oid = d.refobjid AND e.extname = 'kilobase'
    JOIN pg_proc p ON p.oid = d.objid
   WHERE d.classid = 'pg_proc'::regclass AND d.deptype = 'e'
     AND NOT EXISTS (SELECT 1 FROM pg_type t WHERE p.oid IN (t.typinput, t.typoutput, t.typreceive, t.typsend))
     AND (has_function_privilege('anon', p.oid, 'EXECUTE') OR has_function_privilege('authenticated', p.oid, 'EXECUTE'));" | tr -d ' \r')"
if [ "$open_rels" = "0" ] && [ "$open_fns" = "0" ]; then
    pass "relations and functions closed to anon and authenticated"
else
    bad "open to anon/authenticated: $open_rels relations, $open_fns functions"
fi
if sql "SET ROLE anon; SELECT register_matview_refresh('public', 'e2e_mv', 60);" >/dev/null 2>&1; then
    bad "anon registered a refresh job"
else
    pass "anon cannot register a refresh job"
fi
if sql "SET ROLE anon; INSERT INTO matview_refresh_jobs (schema_name, view_name) VALUES ('public', 'x');" >/dev/null 2>&1; then
    bad "anon wrote the refresh schedule"
else
    pass "anon cannot write the refresh schedule"
fi

echo
if [ "$fail" = "0" ]; then echo "E2E PASS"; else echo "E2E FAIL"; fi
exit "$fail"

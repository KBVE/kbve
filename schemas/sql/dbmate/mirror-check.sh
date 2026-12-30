#!/usr/bin/env bash
#
# mirror-check.sh — does schema/ describe what the migrations build?
#
# Brings up two replicas from the same image and bootstrap: one applies
# dbmate/migrations, the other applies the schema/<name>/*.sql mirrors, both
# as postgres like the cluster's dbmate-runner job, then
# diffs their pg_dump --schema-only. Both start from the same supabase init, so
# every difference is a mirror and the migrations disagreeing. Mirrors describe
# current shape rather than history and reference each other across schemas,
# so they are applied in passes until a pass makes no progress; a file that
# never applies is reported with its last error.
#
# Every schema is reported. Only those named in mirror-verified.txt fail the
# run: most mirrors predate this check and have drifted, and a check that
# always fails gets ignored. A schema joins the list once its mirror matches.
#
# What the migrations build must also pass our own lint, ../advisor/kbve.sql.
#
# Usage: mirror-check.sh [--keep]
set -euo pipefail
cd "$(dirname "$0")"

KEEP=0; [ "${1:-}" = "--keep" ] && KEEP=1
OUT=.mirror-check
MIG_PROJECT=mirror-migrations; MIG_PORT=54331
MIR_PROJECT=mirror-schema;     MIR_PORT=54332
. ./replica.sh

[ "$KEEP" = 1 ] || trap 'down $MIG_PROJECT $MIR_PROJECT' EXIT
down $MIG_PROJECT $MIR_PROJECT
rm -rf "$OUT"; mkdir -p "$OUT/errors"

render >/dev/null
start $MIG_PROJECT $MIG_PORT
start $MIR_PROJECT $MIR_PORT
ready $MIG_PROJECT; ready $MIR_PROJECT

echo "==> migrations"
migrate $MIG_PROJECT $MIG_PORT migrations
echo "    $(ls migrations/*.sql | wc -l | tr -d ' ') applied"

echo "==> mirrors"
pending=$(ls ../schema/*/*.sql)
total=$(echo "$pending" | wc -l | tr -d ' ')
pass=0
while [ -n "$pending" ]; do
    pass=$((pass + 1)); left=""
    for f in $pending; do
        name=$(echo "$f" | sed 's#^\.\./schema/##; s#/#__#')
        if in_replica $MIR_PROJECT psql -h 127.0.0.1 -U postgres -d supabase -X -q -1 -v ON_ERROR_STOP=1 \
            < "$f" > "$OUT/errors/$name.log" 2>&1; then
            rm -f "$OUT/errors/$name.log"
        else
            left="$left $f"
        fi
    done
    left=$(echo "$left" | xargs -n1 2>/dev/null || true)
    [ "$left" = "$pending" ] && break
    pending=$left
done
failed=$(echo -n "$pending" | grep -c . || true)
echo "    $((total - failed))/$total applied in $pass passes"

# A schema's dump, plus the public functions its mirror files name: the RPC
# surface lives in public, where a per-schema dump would not see it. Grants
# stay in -- "service_role only" is what a mirror most needs to get right.
schema_facts() {
    local project="$1" schema="$2" fns
    in_replica "$project" pg_dump -U supabase_admin -d supabase --schema-only -n "$schema" 2>/dev/null \
        | grep -vE '^(--|SET |SELECT pg_catalog\.set_config|\\(un)?restrict )' | sed '/^$/d' || true
    fns=$(grep -ohE 'public\.[a-z_][a-z0-9_]*[[:space:]]*\(' ../schema/"$schema"/*.sql 2>/dev/null \
        | sed -E 's/^public\.//; s/[[:space:]]*\($//' | sort -u | paste -sd, - || true)
    [ -n "$fns" ] || return 0
    in_replica "$project" psql -U supabase_admin -d supabase -XAt -c "
        SELECT pg_get_functiondef(p.oid) || E'\n-- owner ' || pg_get_userbyid(p.proowner)
               || E'\n-- acl ' || coalesce(array_to_string(p.proacl, ','), 'default')
          FROM pg_proc p
         WHERE p.pronamespace = 'public'::regnamespace
           AND p.proname = ANY (string_to_array('$fns', ','))
         ORDER BY p.proname, pg_get_function_identity_arguments(p.oid)"
}

verified=$(grep -vE '^\s*(#|$)' mirror-verified.txt)
status=0
echo
printf '%-11s %-10s %s\n' schema state detail
for d in ../schema/*/; do
    s=$(basename "$d")
    schema_facts $MIG_PROJECT "$s" > "$OUT/$s.migrations.sql"
    schema_facts $MIR_PROJECT "$s" > "$OUT/$s.mirror.sql"
    diff -u "$OUT/$s.migrations.sql" "$OUT/$s.mirror.sql" > "$OUT/$s.diff" || true
    unapplied=$(ls "$OUT/errors" | grep -c "^${s}__" || true)
    lines=$(tail -n +3 "$OUT/$s.diff" | grep -c '^[-+]' || true)
    if [ "$unapplied" -gt 0 ]; then
        state=UNAPPLIED; detail="$unapplied file(s): $(grep -h -m1 ERROR "$OUT/errors/${s}__"*.log | head -1 | sed 's/.*ERROR: *//' | cut -c1-80)"
    elif [ "$lines" -gt 0 ]; then
        state=DRIFT; detail="$lines lines, dbmate/$OUT/$s.diff"
    else
        state=OK; detail=""; rm -f "$OUT/$s.diff"
    fi
    if echo "$verified" | grep -qx "$s"; then
        [ "$state" = OK ] || { status=1; state="$state!"; }
    fi
    printf '%-11s %-10s %s\n' "$s" "$state" "$detail"
done

echo
if [ "$status" = 0 ]; then
    echo "MIRROR OK: every schema in mirror-verified.txt matches its migrations"
else
    echo "MIRROR DRIFT: a verified schema (marked !) no longer matches its migrations"
fi

# Not the mirrors' replica: it still has pg_graphql, which a migration drops.
found=$(in_replica $MIG_PROJECT psql -U supabase_admin -d supabase -XAtq -v ON_ERROR_STOP=1 < ../advisor/kbve.sql)
if [ -z "$found" ]; then
    echo "LINT OK: no superuser function is open to PUBLIC beyond the list in advisor/kbve.sql"
else
    status=1
    echo "LINT FAILED: advisor/kbve.sql"
    echo "$found" | cut -d'|' -f7
fi
exit "$status"

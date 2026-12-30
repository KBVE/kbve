#!/usr/bin/env bash
#
# smoke.sh -- every migration, in order, on a fresh replica of the database.
#
#   ./smoke.sh                 # reset, apply, status, down
#   ./smoke.sh --keep          # leave the replica up on localhost:54322
#   ./smoke.sh --rollback      # also take the newest migration down and up again

set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" &> /dev/null && pwd)"
cd "$SCRIPT_DIR"

KEEP=false
ROLLBACK=false
for arg in "$@"; do
    case "$arg" in
        --keep)     KEEP=true ;;
        --rollback) ROLLBACK=true ;;
        *)
            echo "smoke.sh: unknown arg: $arg" >&2
            echo "          usage: $0 [--keep] [--rollback]" >&2
            exit 64
            ;;
    esac
done

COMPOSE_FILE="kilobase-docker-compose.yml"
# supabase/postgres image creates the `supabase` DB inside its
# bundled migrate.sh; dbmate targets that DB as postgres, the user the
# cluster's dbmate-runner job connects as.
DB_NAME="supabase"
DB_USER="postgres"
DB_PASS="postgres"
STACK="kilobase"

DATABASE_URL="postgresql://${DB_USER}:${DB_PASS}@localhost:54322/${DB_NAME}?sslmode=disable&search_path=dbmate,public"
export DATABASE_URL

# Down sections that refuse a stray rollback; --rollback means it.
export PGOPTIONS="${PGOPTIONS:-} -c app.allow_extension_functions_down=on"

echo "==> smoke ($STACK / $COMPOSE_FILE / db=$DB_NAME user=$DB_USER)"

docker compose -f "$COMPOSE_FILE" down -v >/dev/null 2>&1 || true

echo "==> bringing $STACK up clean (volume nuked)"
python3 cluster-config.py
docker compose -f "$COMPOSE_FILE" up -d

echo "==> waiting for postgres + supabase migrate.sh to settle"
ATTEMPTS=0
until PGPASSWORD="$DB_PASS" psql -h localhost -p 54322 -U "$DB_USER" -d "$DB_NAME" -c 'SELECT 1 FROM auth.users LIMIT 0' >/dev/null 2>&1; do
    ATTEMPTS=$((ATTEMPTS + 1))
    if [[ "$ATTEMPTS" -gt 90 ]]; then
        echo "smoke.sh: postgres + supabase init did not settle within 90 attempts" >&2
        docker compose -f "$COMPOSE_FILE" logs --tail=40 >&2
        exit 1
    fi
    sleep 2
done
echo "    ready after $ATTEMPTS attempts"
echo "==> waiting for GoTrue's auth migrations"
# Its container exits as soon as it is done, often before anything waits on
# it, so read its state rather than `compose wait`, which returns 1 for a
# container that has already stopped.
gotrue_ok() { [ "$(docker inspect -f '{{.State.Status}} {{.State.ExitCode}}' "$(docker compose -f "$COMPOSE_FILE" ps -aq gotrue-migrate)" 2>/dev/null)" = "exited 0" ]; }
for _ in $(seq 1 120); do gotrue_ok && break; sleep 2; done
gotrue_ok || { docker compose -f "$COMPOSE_FILE" logs --tail=20 gotrue-migrate >&2; exit 1; }

echo "==> applying all migrations"
dbmate --no-dump-schema --migrations-dir migrations up

echo "==> migration status"
dbmate --no-dump-schema --migrations-dir migrations status | tail -5

if [[ "$ROLLBACK" == "true" ]]; then
    echo "==> rolling back latest migration"
    dbmate --no-dump-schema --migrations-dir migrations rollback
    echo "==> re-applying after rollback"
    dbmate --no-dump-schema --migrations-dir migrations up
fi

if [[ "$KEEP" == "true" ]]; then
    echo "==> smoke complete ($STACK); stack left running on localhost:54322 (db=$DB_NAME)"
else
    echo "==> tearing down $STACK"
    docker compose -f "$COMPOSE_FILE" down -v
    echo "==> smoke complete ($STACK)"
fi

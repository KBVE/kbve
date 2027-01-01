# shellcheck shell=bash
# Sourced by test-changed.sh, test-migration.sh, mirror-check.sh and replica-up.sh: kilobase
# replicas, one per name, as compose projects. Call render before the first start.
COMPOSE=kilobase-docker-compose.yml

# psql, dbmate and the server itself read these, and a PGHOSTADDR wins over a named host.
unset "${!PG@}" "${!DBMATE_@}"

render() { python3 cluster-config.py; }

down() { for p in "$@"; do docker compose -p "$p" -f "$COMPOSE" down -v >/dev/null 2>&1 || true; done; }

start() { KILOBASE_PORT=$2 docker compose -p "$1" -f "$COMPOSE" up -d >/dev/null 2>&1; }

# in_replica <project> <command...>, as the image's postgres user
in_replica() { local p="$1"; shift; docker exec -i "$p-postgres-1" "$@"; }

inner_port() { echo 5432; }

system_id() { in_replica "$1" pg_controldata /var/lib/postgresql/data | sed -n 's/^Database system identifier: *//p'; }

replica_log() { docker logs "$1-postgres-1" 2>&1; }

gotrue_migrated() {
    for _ in $(seq 1 120); do
        [ "$(docker inspect -f '{{.State.Status}} {{.State.ExitCode}}' "$(docker compose -p "$1" -f "$COMPOSE" ps -aq gotrue-migrate)" 2>/dev/null)" = "exited 0" ] && return 0
        sleep 2
    done
    return 1
}

# replica_psql <project> <user> <options...>
replica_psql() {
    local p="$1" user="$2"; shift 2
    in_replica "$p" psql -h 127.0.0.1 -p "$(inner_port "$p")" -U "$user" -d supabase -X "$@"
}

# must_reach <project> <psql command...>: exits unless that command ends at the
# server started as <project>, by the identifier initdb gave its data directory.
must_reach() {
    local p="$1" want got; shift
    want=$(system_id "$p") || true
    got=$("$@" -wXAtc 'SELECT system_identifier FROM pg_control_system()' </dev/null) || true
    [ -n "$want" ] && [ "$want" = "$got" ] && return 0
    echo "STOPPED: this connection does not end at the replica $p (system identifier '$got', not '$want'); nothing was written" >&2
    exit 1
}

# The bootstrap's last statement creates kilobase, so its presence means the
# whole init chain ran and the temporary init server has handed over.
ready() {
    for _ in $(seq 1 120); do
        if replica_psql "$1" supabase_admin -Atc "SELECT 1 FROM pg_extension WHERE extname = 'kilobase'" 2>/dev/null </dev/null | grep -q 1; then
            must_reach "$1" replica_psql "$1" supabase_admin
            gotrue_migrated "$1" && return 0
            echo "$1 GoTrue migrations failed" >&2; exit 1
        fi
        sleep 2
    done
    echo "$1 never finished init" >&2; replica_log "$1" | tail -20 >&2; exit 1
}

# run_dbmate <migrations-dir> <command>, without the .env dbmate would read here.
run_dbmate() { dbmate --env-file /dev/null --no-dump-schema --migrations-dir "$@"; }

# migrate <project> <port> <migrations-dir>, as postgres like the cluster's dbmate-runner job.
migrate() {
    local url="postgresql://postgres:postgres@127.0.0.1:$2/supabase?sslmode=disable"
    must_reach "$1" psql "$url"
    DATABASE_URL="$url&search_path=dbmate,public" run_dbmate "$3" up >/dev/null
}

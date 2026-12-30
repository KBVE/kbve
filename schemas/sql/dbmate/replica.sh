# shellcheck shell=bash
# Sourced by test-changed.sh and mirror-check.sh: replicas of the database, one per
# name, as compose projects. Call render before the first start.
COMPOSE=kilobase-docker-compose.yml

render() { python3 cluster-config.py; }

down() { for p in "$@"; do docker compose -p "$p" -f "$COMPOSE" down -v >/dev/null 2>&1 || true; done; }

start() { KILOBASE_PORT=$2 docker compose -p "$1" -f "$COMPOSE" up -d >/dev/null 2>&1; }

# in_replica <project> <command...>, as the image's postgres user
in_replica() { local p="$1"; shift; docker exec -i "$p-postgres-1" "$@"; }

replica_log() { docker logs "$1-postgres-1" 2>&1; }

gotrue_migrated() {
    for _ in $(seq 1 120); do
        [ "$(docker inspect -f '{{.State.Status}} {{.State.ExitCode}}' "$(docker compose -p "$1" -f "$COMPOSE" ps -aq gotrue-migrate)" 2>/dev/null)" = "exited 0" ] && return 0
        sleep 2
    done
    return 1
}

# The bootstrap's last statement creates kilobase, so its presence means the
# whole init chain ran and the temporary init server has handed over.
ready() {
    for _ in $(seq 1 120); do
        if in_replica "$1" psql -h 127.0.0.1 -U supabase_admin -d supabase -XAtc "SELECT 1 FROM pg_extension WHERE extname = 'kilobase'" 2>/dev/null </dev/null | grep -q 1; then
            gotrue_migrated "$1" && return 0
            echo "$1 GoTrue migrations failed" >&2; exit 1
        fi
        sleep 2
    done
    echo "$1 never finished init" >&2; replica_log "$1" | tail -20 >&2; exit 1
}

# migrate <project> <port> <migrations-dir>, as postgres like the cluster's dbmate-runner job.
migrate() {
    DATABASE_URL="postgresql://postgres:postgres@localhost:$2/supabase?sslmode=disable&search_path=dbmate,public" \
        dbmate --no-dump-schema --migrations-dir "$3" up >/dev/null
}

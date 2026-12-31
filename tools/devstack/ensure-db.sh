#!/usr/bin/env bash
#
# ensure-db.sh <name> [role] — give a project its own database in the shared
# devstack Postgres, idempotently.
#
# Postgres has no CREATE DATABASE IF NOT EXISTS, and a project's dev-up task
# should not fail the second time it runs, so the existence check is a query
# rather than an error swallowed after the fact.
#
# The role owns the database and shares its name. The password is the role name
# too: this is a container on a developer's laptop with a port bound to
# localhost, and a secret that is written down in the repository is not a
# secret -- it is a login that pretends to be one.
set -euo pipefail

name="${1:-}"
role="${2:-$name}"

if [[ -z "$name" ]]; then
    echo "usage: ensure-db.sh <name> [role]" >&2
    exit 64
fi

# Postgres identifiers are what this interpolates into, so refuse anything that
# would need quoting rather than quoting it.
if [[ ! "$name" =~ ^[a-z][a-z0-9_]*$ || ! "$role" =~ ^[a-z][a-z0-9_]*$ ]]; then
    echo "ensure-db.sh: '$name'/'$role' must be lowercase alphanumeric with underscores" >&2
    exit 64
fi

container="$(docker compose -f "$(dirname "$0")/compose.dev.yaml" ps -q postgres)"
if [[ -z "$container" ]]; then
    echo "ensure-db.sh: the devstack postgres is not running -- moon run devstack:dev-up" >&2
    exit 1
fi

# supabase_admin, not postgres: the kilobase image runs initdb as that user and
# it is the one that owns the Supabase-managed schemas.
psql() { docker exec -i "$container" psql -v ON_ERROR_STOP=1 -U supabase_admin -d supabase "$@"; }

if [[ -z "$(psql -tAc "SELECT 1 FROM pg_roles WHERE rolname = '$role'")" ]]; then
    psql -c "CREATE ROLE $role LOGIN PASSWORD '$role'"
    echo "ensure-db.sh: created role $role"
fi

if [[ -z "$(psql -tAc "SELECT 1 FROM pg_database WHERE datname = '$name'")" ]]; then
    psql -c "CREATE DATABASE $name OWNER $role"
    echo "ensure-db.sh: created database $name"
fi

echo "postgres://$role:$role@localhost:54320/$name?sslmode=disable"

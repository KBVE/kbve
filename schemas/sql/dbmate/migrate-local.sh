#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
DATABASE_URL="postgresql://postgres:postgres@localhost:${KILOBASE_PORT:-54322}/supabase?sslmode=disable&search_path=dbmate,public"
export DATABASE_URL
exec dbmate --env-file /dev/null --no-dump-schema --migrations-dir migrations "$@"

#!/bin/sh
# usage: smoke.sh IMAGE
# The base matches the version, the extensions work, and it starts the way the cluster starts it.
set -eu
cd "$(dirname "$0")"
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' version.toml)
grep -q "^ARG SUPABASE_BASE=supabase/postgres:${version%%-*}@sha256:" Dockerfile || {
    echo "version.toml says $version, and the Dockerfile starts from another supabase/postgres" >&2
    exit 1
}
export KILOBASE_IMAGE="$1"
bash image_e2e.sh
bash scripts/cnpg_shape_check.sh

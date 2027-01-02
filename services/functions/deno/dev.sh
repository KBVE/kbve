#!/bin/sh
set -eu
cd "$(dirname "$0")"
for path in functions/* functions/_shared/*; do
    [ "$path" = functions/_shared ] || set -- "$@" -v "$PWD/$path:/home/deno/$path:ro"
done
exec docker run --rm --init -p 127.0.0.1:9000:9000 \
    -e JWT_SECRET -e VERIFY_JWT -e SUPABASE_URL -e SUPABASE_ANON_KEY -e SUPABASE_SERVICE_ROLE_KEY \
    "$@" kbve/edge:local start --main-service /home/deno/functions/main -p 9000

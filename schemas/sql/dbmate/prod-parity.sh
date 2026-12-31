#!/usr/bin/env bash
#
# prod-parity.sh — does what the migrations build match production?
#
# Fingerprints our schemas on a production standby and on a local replica
# built from dbmate/migrations (mirror-check.sh --keep or smoke.sh --keep),
# then diffs them. Read-only on both; the standby refuses writes anyway.
#
# PROD_TXT=<file> takes production's facts from a saved fingerprint (.gz or
# plain) instead of a standby.
#
# Usage: [PROD_TXT=facts.txt.gz] prod-parity.sh [local-container]   (default mirror-migrations-postgres-1)
set -euo pipefail
cd "$(dirname "$0")"

NS=${NS:-kilobase}
LOCAL=${1:-mirror-migrations-postgres-1}
OUT=.prod-parity
IGNORE=$(grep -vE '^\s*(#|$)' prod-parity-ignore.txt | paste -sd'|' -)

mkdir -p "$OUT"
if [ -n "${PROD_TXT:-}" ]; then
    SOURCE=$PROD_TXT
    case "$PROD_TXT" in
        *.gz) prod_facts() { gunzip -c "$PROD_TXT"; } ;;
        *) prod_facts() { cat "$PROD_TXT"; } ;;
    esac
else
    STANDBY=${STANDBY:-$(kubectl get pods -n "$NS" -l cnpg.io/cluster=supabase-cluster,cnpg.io/instanceRole=replica -o jsonpath='{.items[0].metadata.name}')}
    [[ $STANDBY =~ ^[a-z0-9]([-.a-z0-9]*[a-z0-9])?$ ]] \
        || { printf 'the standby is not a pod name, so nothing was checked: %q\n' "$STANDBY" >&2; exit 2; }
    SOURCE=$STANDBY
    [ "$(kubectl exec -n "$NS" "$STANDBY" -c postgres -- psql -d supabase -XAtc 'SELECT pg_is_in_recovery()')" = t ] \
        || { echo "$STANDBY is not a standby" >&2; exit 2; }
    prod_facts() { kubectl exec -i -n "$NS" "$STANDBY" -c postgres -- psql -d supabase -XAtq -v ON_ERROR_STOP=1 < prod-parity.sql; }
fi

prod_facts | grep -Ev "$IGNORE" | LC_ALL=C sort > "$OUT/prod.txt"
docker exec -i "$LOCAL" psql -U supabase_admin -d supabase -XAtq -v ON_ERROR_STOP=1 < prod-parity.sql | grep -Ev "$IGNORE" | LC_ALL=C sort > "$OUT/local.txt"

if diff "$OUT/local.txt" "$OUT/prod.txt" > "$OUT/diff.txt"; then
    echo "PARITY OK: $(wc -l < "$OUT/prod.txt" | tr -d ' ') facts match ($SOURCE vs $LOCAL)"
    exit 0
fi
echo "PARITY DRIFT: < only in the migrations, > only in production ($OUT/diff.txt)"
grep -E '^[<>]' "$OUT/diff.txt" | awk '{split($3, a, "."); print $1, $2, a[1]}' | sort | uniq -c
exit 1

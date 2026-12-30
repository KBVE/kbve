#!/usr/bin/env bash
#
# test-changed.sh -- tests every migration this checkout adds or edits against
# the image production runs, then the mirrors, on a fresh replica it removes.
#
# Usage: test-changed.sh [--list] [--base <ref> | --since <commit>] [migration ...]
#   --list   only name the migrations and fail on one whose name or test will not do;
#            needs git alone, so CI runs it
#   --base   what "changed" is measured from, at the common commit (default origin/main)
#   --since  the same, from exactly that commit, which a shallow clone can do
set -euo pipefail
cd "$(dirname "$0")"

LIST=0; BASE=origin/main; SINCE=""; NAMED=""
while [ $# -gt 0 ]; do
    case "$1" in
        --list) LIST=1 ;;
        --base) BASE="${2:?--base needs a ref}"; shift ;;
        --since) SINCE="${2:?--since needs a commit}"; shift ;;
        -*) echo "usage: $0 [--list] [--base <ref> | --since <commit>] [migration ...]" >&2; exit 64 ;;
        *) NAMED="$NAMED $(basename "$1" .sql)" ;;
    esac
    shift
done

if [ -z "$NAMED" ]; then
    from=${SINCE:-$(git merge-base "$BASE" HEAD)} || { echo "no common commit with $BASE; fetch it first" >&2; exit 69; }
    changed=$(git diff --no-renames --name-only --diff-filter=d --relative "$from" -- migrations migration-tests)
    fresh=$(git ls-files --others --exclude-standard -- migrations migration-tests)
    # dbmate applies any name that starts with digits, so one this script cannot read must not pass as "nothing changed".
    odd=$(printf '%s\n%s\n' "$changed" "$fresh" | grep -vE '^$|^migrations/[0-9]{14}_[a-z0-9_]+\.sql$|^migration-tests/[0-9]{14}_[a-z0-9_]+\.test\.sql$' || true)
    [ -z "$odd" ] || { printf 'not named <14 digits>_<a-z0-9_>.sql, or .test.sql for a test:\n%s\n' "$odd" >&2; exit 1; }
    # Production keeps what an applied migration did, so its file is history: gone or with another up part it no longer
    # says what is there. The down part runs only on a rollback and is tested again, so it may still be mended.
    up() { awk '/^--[[:space:]]*migrate:down/ { exit } { print }'; }
    rewritten=0
    while read -r f; do
        [ -n "$f" ] || continue
        if [ -f "$f" ]; then
            [ "$(git show "$from:./$f" | up)" != "$(up < "$f")" ] || continue
            is=$(git hash-object "$f"); how="has another up part"
        else
            is=gone; how="is gone or renamed"
        fi
        awk -v n="$(basename "$f" .sql)" -v is="$is" '$1 == n && $2 == is && NF > 2 { found = 1 } END { exit !found }' rewritten.txt 2>/dev/null && continue
        printf '%s is on main and %s. Add a new migration instead. If production never applied it, a person may allow this with a line in rewritten.txt:\n%s %s <why>\n' \
            "$f" "$how" "$(basename "$f" .sql)" "$is" >&2
        rewritten=1
    done <<< "$(git diff --no-renames --name-only --diff-filter=DMT --relative "$from" -- migrations)"
    [ "$rewritten" = 0 ] || exit 1
    untested=$(git diff --no-renames --name-only --diff-filter=D --relative "$from" -- migration-tests \
        | sed -n -E 's#^migration-tests/([0-9]+_[a-z0-9_]+)\.test\.sql$#\1#p' \
        | while read -r m; do [ ! -f "migrations/$m.sql" ] || echo "migrations/$m.sql"; done)
    NAMED=$(printf '%s\n%s\n%s\n' "$changed" "$fresh" "$untested" | sed -n -E 's#^(migrations|migration-tests)/([0-9]+_[a-z0-9_]+)(\.test)?\.sql$#\2#p' | sort -u)
fi
[ -n "${NAMED// /}" ] || { echo "no migration changed since $BASE"; exit 0; }

# A semicolon outside comments and quoted text, under ASSERT_AFTER_UP.
asserts_up() {
    awk '/^-- (SEED|ASSERT_AFTER_UP|ASSERT_AFTER_DOWN) *$/ { on = ($2 == "ASSERT_AFTER_UP"); depth = 0; quote = ""; next }
         on { for (i = 1; i <= length($0); i++) {
                  c = substr($0, i, 1); two = substr($0, i, 2)
                  if (quote != "") { if (c == quote) quote = "" }
                  else if (two == "/*") { depth++; i++ }
                  else if (depth) { if (two == "*/") { depth--; i++ } }
                  else if (two == "--") break
                  else if (c == "\047" || c == "\"") quote = c
                  else if (c == ";") found = 1 } }
         END { exit !found }' "$1"
}

missing=0
for m in $NAMED; do
    [ -f "migrations/$m.sql" ] || { echo "no such migration: $m" >&2; missing=1; continue; }
    if [ ! -f "migration-tests/$m.test.sql" ]; then
        echo "$m has no migration-tests/$m.test.sql" >&2; missing=1
    elif ! asserts_up "migration-tests/$m.test.sql"; then
        echo "migration-tests/$m.test.sql has no statement under -- ASSERT_AFTER_UP" >&2; missing=1
    else
        echo "$m"
    fi
done
[ "$missing" = 0 ] || exit 1
[ "$LIST" = 0 ] || exit 0

# mirror-check's replicas have fixed names, so one run at a time on a machine.
LOCK="${TMPDIR:-/tmp}/kbve-sql-test-changed.lock"
for i in $(seq 1 180); do
    if mkdir "$LOCK" 2>/dev/null; then echo $$ > "$LOCK/pid"; break; fi
    holder=$(cat "$LOCK/pid" 2>/dev/null || true)
    if [ -n "$holder" ] && ! kill -0 "$holder" 2>/dev/null; then rm -rf "$LOCK"; continue; fi
    [ "$i" = 1 ] && echo "waiting for another run (pid ${holder:-unknown})"
    [ "$i" = 180 ] && { echo "still locked after 15 minutes: $LOCK" >&2; exit 75; }
    sleep 5
done

export COMPOSE_PROJECT_NAME=sql-test-changed KILOBASE_PORT=54341
unset DATABASE_URL PSQL_URL
. ./replica.sh
clean() { down "$COMPOSE_PROJECT_NAME"; }
trap 'clean; rm -rf "$LOCK"' EXIT
clean

for m in $NAMED; do ./test-migration.sh "$m"; done
clean
env -u COMPOSE_PROJECT_NAME -u KILOBASE_PORT ./mirror-check.sh
echo "ALL PASSED: $(echo "$NAMED" | wc -w | tr -d ' ') migration(s) and the mirrors, on $(docker compose -f kilobase-docker-compose.yml config --images postgres | grep kilobase)"

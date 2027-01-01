#!/usr/bin/env bash
# usage: test-sql.sh BASE
# Tests the migrations changed since BASE, and that schema/ describes what they all build.
set -euo pipefail
cd "$(dirname "$0")/../../schemas/sql/dbmate"

DBMATE_VERSION=2.37.0
DBMATE_SHA256=f855e99a0f0a81322014bf686b1cb820d2b4d8074e4eadafd64b851b80ecb15a
if [ -n "${CI:-}" ]; then
    bin=$(mktemp -d)
    curl -fsSL --retry 3 -o "$bin/dbmate" "https://github.com/amacneil/dbmate/releases/download/v$DBMATE_VERSION/dbmate-linux-amd64"
    echo "$DBMATE_SHA256  $bin/dbmate" | sha256sum -c -
    chmod 755 "$bin/dbmate"
    export PATH="$bin:$PATH"
fi

# An image that has not been published yet is built from this checkout.
image=$(docker compose -f kilobase-docker-compose.yml config --images postgres | grep kilobase)
if ! docker image inspect "$image" >/dev/null 2>&1 && ! docker pull -q "$image"; then
    docker build -t "$image" ../../../services/kilobase
fi

python3 test_test_changed.py
python3 test_replica.py
# The pull request that brings the migrations here has no older ones to compare with.
if git cat-file -e "$1:schemas/sql/dbmate/migrations" 2>/dev/null; then
    names=$(./test-changed.sh --list --base "$1")
else
    names='no migration changed'
fi
case "$names" in
    'no migration changed'*)
        names=$(basename "$(printf '%s\n' migration-tests/*.test.sql | tail -1)" .test.sql)
        echo "No migration changed. Testing the newest, and the mirrors." ;;
esac
# shellcheck disable=SC2086 # one argument a name
./test-changed.sh $names

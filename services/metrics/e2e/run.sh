#!/usr/bin/env bash
# End-to-end test: boots real ClickHouse + the metrics binary, drives the public
# ingest endpoint, and asserts rows land in CH correctly sanitized.
#
# Usage: services/metrics/e2e/run.sh
# Requires: docker compose, curl.
set -euo pipefail

cd "$(dirname "$0")"

INGEST="http://localhost:5500/api/v1/ingest/errors"
INGEST_PERF="http://localhost:5500/api/v1/ingest/perf"
INGEST_EVENTS="http://localhost:5500/api/v1/ingest/events"
TOKEN="e2e-secret-token"
JWT_SECRET="e2e-jwt-secret-that-is-long-enough"
CH_ADMIN_PASSWORD="e2e-admin-password"
INGEST_PASSWORD="e2e-ch-password"
PASS=0

fail() {
    echo "FAIL: $*" >&2
    echo "--- metrics logs ---" >&2
    docker compose logs metrics 2>&1 | tail -40 >&2 || true
    exit 1
}

cleanup() {
    docker compose down -v --remove-orphans >/dev/null 2>&1 || true
}
trap cleanup EXIT

# Admin, not the ingest user: assertions need to read system tables and seed
# rows, and giving the ingest user those rights would hide exactly the class of
# privilege gap this harness exists to catch.
ch() {
    docker compose exec -T clickhouse-01 clickhouse-client \
        --user admin --password "$CH_ADMIN_PASSWORD" -q "$1"
}

# The production scripts, run the way the cluster runs them.
run_setup() {
    docker compose run --rm -T setup /bin/sh /scripts/setup.sh
}
run_grants() {
    docker compose run --rm -T setup /bin/sh /scripts/grants.sh
}

b64url() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }

# An HS256 service_role token. The read paths are staff-gated, and asserting
# only that they reject anonymous callers would leave every line past the guard
# untested -- the SQL included.
mint_jwt() {
    hdr=$(printf '%s' '{"alg":"HS256","typ":"JWT"}' | b64url)
    pay=$(printf '{"sub":"e2e","role":"service_role","exp":%s}' "$(($(date +%s) + 3600))" | b64url)
    unsigned="${hdr}.${pay}"
    sig=$(printf '%s' "$unsigned" | openssl dgst -sha256 -hmac "$JWT_SECRET" -binary | b64url)
    printf '%s.%s' "$unsigned" "$sig"
}

read_api() {
    curl -s -H "authorization: Bearer $(mint_jwt)" "http://localhost:5500$1"
}

echo "==> Starting the ClickHouse cluster"
docker compose up -d clickhouse-01 clickhouse-02

echo "==> Waiting for both shards to join the cluster"
shards=""
for _ in $(seq 1 60); do
    n=$(ch "SELECT count() FROM system.clusters WHERE cluster='cluster'" 2>/dev/null || true)
    if [ "$n" = "2" ]; then
        shards=1
        break
    fi
    sleep 2
done
[ -n "$shards" ] || fail "the 'cluster' remote_servers entry never came up with two shards"

./extract-scripts.sh

# Production's ingest user is a SQL user in local_directory storage holding only
# what the grants job hands it. The XML-defined users the ClickHouse image
# creates from environment variables hold every privilege implicitly -- which is
# why running the harness as one of those made a missing REMOTE grant invisible.
echo "==> Creating the ingest user with production's privilege model"
ch "CREATE USER IF NOT EXISTS kbve_ingest ON CLUSTER 'cluster' IDENTIFIED BY '$INGEST_PASSWORD'" >/dev/null

echo "==> Applying grants (apps/kube/clickhouse/manifests/ch-ingest-grants-job.yaml)"
run_grants || fail "the production grants script failed"

echo "==> Applying the schema (apps/kube/metrics/manifest/telemetry-ch-setup-job.yaml)"
run_setup || fail "the production setup script failed"

echo "==> Building + starting metrics"
docker compose up -d --build metrics

echo "==> Waiting for metrics readiness"
ready=""
for _ in $(seq 1 60); do
    code=$(curl -s -o /dev/null -w '%{http_code}' http://localhost:5500/readiness || true)
    if [ "$code" = "200" ]; then
        ready=1
        break
    fi
    sleep 2
done
[ -n "$ready" ] || fail "metrics never became ready"

echo "==> Case 1: missing token is rejected (401)"
code=$(curl -s -o /dev/null -w '%{http_code}' -X POST "$INGEST" \
    -H 'content-type: application/json' \
    -d '{"events":[{"project":"e2e","message":"no token"}]}')
[ "$code" = "401" ] || fail "expected 401 without token, got $code"

# The control character is written as a JSON \u escape, not as a raw byte: a
# raw 0x01 inside a string is invalid JSON and serde rejects the whole body
# before the sanitizer is reached, so the raw form tested nothing.
echo "==> Case 2: valid batch is accepted (202)"
body=$(curl -s -X POST "$INGEST" \
    -H 'content-type: application/json' \
    -H "x-kbve-ingest: $TOKEN" \
    -d '{"events":[{
          "project":"e2e",
          "message":"boom\u0001ctrl",
          "platform":"HACKER",
          "environment":"chaos",
          "error_type":"TypeError",
          "stack":"at foo\nat bar",
          "url":"https://example.com/p?secret=1",
          "handled":false
        }]}')
echo "    response: $body"
echo "$body" | grep -q '"accepted":1' || fail "expected accepted:1, got $body"

echo "==> Waiting for flush"
sleep 3

echo "==> Case 3: row landed in ClickHouse, sanitized"
count=$(ch "SELECT count() FROM telemetry.errors_distributed WHERE project='e2e'")
[ "$count" -ge 1 ] || fail "expected >=1 row in CH, got $count"

platform=$(ch "SELECT platform FROM telemetry.errors_distributed WHERE project='e2e' LIMIT 1")
[ "$platform" = "web" ] || fail "platform not clamped to allowlist (got '$platform')"

message=$(ch "SELECT message FROM telemetry.errors_distributed WHERE project='e2e' LIMIT 1")
[ "$message" = "boomctrl" ] || fail "control char not stripped from message (got '$message')"

url=$(ch "SELECT url FROM telemetry.errors_distributed WHERE project='e2e' LIMIT 1")
[ "$url" = "https://example.com/p" ] || fail "url query string not stripped (got '$url')"

echo "==> Case 4: perf ingest lands a normalized Web Vitals sample"
body=$(curl -s -X POST "$INGEST_PERF" \
    -H 'content-type: application/json' \
    -H "x-kbve-ingest: $TOKEN" \
    -d '{"events":[
          {"project":"e2e","metric":"  LCP ","value":1234.5,"rating":"GOOD",
           "navigation_type":"teleport","url":"https://example.com/p?secret=1",
           "session_id":"s1"},
          {"project":"e2e","metric":"made_up","value":1},
          {"project":"e2e","metric":"lcp","value":-1}
        ]}')
echo "    response: $body"
# Two of the three are unusable: an unknown metric would poison a quantile, and
# a negative duration is not a measurement. Both are dropped, not rejected.
echo "$body" | grep -q '"accepted":1' || fail "expected accepted:1 for perf, got $body"
echo "$body" | grep -q '"dropped":2' || fail "expected dropped:2 for perf, got $body"

echo "==> Case 5: product ingest lands a normalized named event"
body=$(curl -s -X POST "$INGEST_EVENTS" \
    -H 'content-type: application/json' \
    -H "x-kbve-ingest: $TOKEN" \
    -d '{"events":[{"project":"e2e","name":"  Signup_Completed ","session_id":"s1",
                    "url":"https://example.com/join?ref=x"}]}')
echo "    response: $body"
echo "$body" | grep -q '"accepted":1' || fail "expected accepted:1 for product, got $body"

sleep 3

metric=$(ch "SELECT metric FROM telemetry.perf_distributed WHERE project='e2e' LIMIT 1")
[ "$metric" = "lcp" ] || fail "perf metric not normalized (got '$metric')"
rating=$(ch "SELECT rating FROM telemetry.perf_distributed WHERE project='e2e' LIMIT 1")
[ "$rating" = "good" ] || fail "perf rating not normalized (got '$rating')"
nav=$(ch "SELECT navigation_type FROM telemetry.perf_distributed WHERE project='e2e' LIMIT 1")
[ -z "$nav" ] || fail "unknown navigation_type should be left blank (got '$nav')"
purl=$(ch "SELECT url FROM telemetry.perf_distributed WHERE project='e2e' LIMIT 1")
[ "$purl" = "https://example.com/p" ] || fail "perf url query not stripped (got '$purl')"

name=$(ch "SELECT name FROM telemetry.events_distributed WHERE project='e2e' LIMIT 1")
[ "$name" = "signup_completed" ] || fail "product name not normalized (got '$name')"

# The rollup views are what the dashboard reads; a view that does not survive
# contact with real rows is a dashboard that 502s.
# round(x, 1) rather than round(x): ClickHouse rounds halves to even, so the
# single sample of 1234.5 comes back as 1234 and the assertion reads as a bug in
# the view rather than in the expectation.
p75=$(ch "SELECT round(p75, 1) FROM telemetry.perf_summary WHERE project='e2e' AND metric='lcp'")
[ "$p75" = "1234.5" ] || fail "perf_summary p75 wrong (got '$p75')"
evcount=$(ch "SELECT events FROM telemetry.event_counts WHERE project='e2e' AND name='signup_completed'")
[ "$evcount" = "1" ] || fail "event_counts wrong (got '$evcount')"

echo "==> Case 6: every table and view the schema source defines exists"
# The DDL is generated from schemas/clickhouse/schema/telemetry.sql into the
# production setup job, and that job is what ran above. Asserting the object
# list here is what makes the generated script a real check on the source
# rather than a file that happens to parse.
for obj in errors_distributed perf_distributed events_distributed \
    error_groups perf_summary event_counts; do
    found=$(ch "SELECT count() FROM system.tables WHERE database='telemetry' AND name='$obj'")
    [ "$found" = "1" ] || fail "telemetry.$obj missing from the applied schema"
done

echo "==> Case 7: recovery drill -- the schema is wiped and rebuilt from source"
# The question this answers: if ClickHouse comes back empty, does anything
# notice, and can the schema be put back from what is in the repo? Both halves
# have failed before -- readiness used to latch on its first success, so a
# service whose database vanished went on reporting ready while discarding every
# row it accepted.
ch "DROP DATABASE telemetry ON CLUSTER 'cluster' SYNC" >/dev/null

degraded=""
for _ in $(seq 1 30); do
    code=$(curl -s -o /dev/null -w '%{http_code}' http://localhost:5500/readiness || true)
    if [ "$code" = "503" ]; then
        degraded=1
        break
    fi
    sleep 1
done
[ -n "$degraded" ] || fail "readiness stayed green after the database was dropped"

# Rebuild by running the production setup job, which is what an operator would
# actually have: the Argo hook re-runs on the next sync. Reapplying a
# single-node SQL file proved only that the file parsed.
run_setup || fail "the production setup script could not rebuild the schema"

recovered=""
for _ in $(seq 1 30); do
    code=$(curl -s -o /dev/null -w '%{http_code}' http://localhost:5500/readiness || true)
    if [ "$code" = "200" ]; then
        recovered=1
        break
    fi
    sleep 1
done
[ -n "$recovered" ] || fail "readiness never recovered after the schema was reapplied"

echo "==> Case 8: ingest works again after recovery"
body=$(curl -s -X POST "$INGEST" \
    -H 'content-type: application/json' \
    -H "x-kbve-ingest: $TOKEN" \
    -d '{"events":[{"project":"e2e","message":"after the wipe"}]}')
echo "$body" | grep -q '"accepted":1' || fail "expected accepted:1 after recovery, got $body"
sleep 3
count=$(ch "SELECT count() FROM telemetry.errors_distributed WHERE project='e2e'")
[ "$count" -ge 1 ] || fail "no rows landed after recovery, got $count"

echo "==> Case 9: read endpoints refuse an anonymous caller"
for path in /api/v1/groups /api/v1/perf /api/v1/product; do
    code=$(curl -s -o /dev/null -w '%{http_code}' "http://localhost:5500$path")
    [ "$code" = "401" ] || fail "expected 401 on $path without a token, got $code"
done

echo "==> Case 10: read endpoints return the rollups to a staff caller"
# Seeded directly rather than through ingest: the recovery drill above wiped the
# rows Cases 4 and 5 ingested, and what is under test here is the projection and
# the view behind it, not the write path.
ch "INSERT INTO telemetry.perf_distributed (project, metric, value, rating, session_id)
    VALUES ('e2e','lcp',1234.5,'good','s1'), ('e2e','lcp',900,'good','s2')" >/dev/null
ch "INSERT INTO telemetry.events_distributed (project, name, session_id, user_id)
    VALUES ('e2e','signup_completed','s1','u1')" >/dev/null

body=$(read_api "/api/v1/perf?project=e2e")
echo "    perf: $body"
echo "$body" | grep -q '"metric":"lcp"' || fail "perf read missing the lcp rollup: $body"
echo "$body" | grep -q '"samples":"2"' || fail "perf read sample count wrong: $body"

body=$(read_api "/api/v1/product?project=e2e")
echo "    product: $body"
echo "$body" | grep -q '"name":"signup_completed"' || fail "product read missing the event: $body"
echo "$body" | grep -q '"events":"1"' || fail "product read count wrong: $body"

body=$(read_api "/api/v1/groups?project=e2e")
echo "$body" | grep -q '"sample_message"' || fail "groups read returned nothing: $body"

echo "==> Case 11: an unknown project reads as empty, not as an error"
body=$(read_api "/api/v1/perf?project=nope")
echo "$body" | grep -q '"perf":\[\]' || fail "expected an empty list for an unknown project: $body"

echo "==> Case 12: a window excludes rows older than it"
# Two samples for one metric, eight days apart. A 24h window must see only the
# recent one; the all-time view must see both.
ch "INSERT INTO telemetry.perf_distributed (timestamp, project, metric, value, session_id)
    VALUES (now() - INTERVAL 8 DAY, 'win', 'lcp', 5000, 'old'),
           (now(), 'win', 'lcp', 1000, 'new')" >/dev/null
sleep 1

recent=$(read_api "/api/v1/perf?project=win&since_hours=24")
echo "    24h: $recent"
echo "$recent" | grep -q '"samples":"1"' || fail "a 24h window should see one sample: $recent"

alltime=$(read_api "/api/v1/perf?project=win")
echo "$alltime" | grep -q '"samples":"2"' || fail "the all-time read should see both: $alltime"

echo "==> Case 13: a window wide enough agrees with the view it replaces"
# The windowed path aggregates from the base table while the default path reads
# the rollup view. They are two pieces of SQL that must mean the same thing, so
# a window covering every row has to produce the same answer -- otherwise the
# number a dashboard shows depends on whether a window was asked for.
wide=$(read_api "/api/v1/perf?project=win&since_hours=720")
for field in '"samples":"2"' '"metric":"lcp"'; do
    echo "$wide" | grep -q "$field" || fail "wide window missing $field: $wide"
    echo "$alltime" | grep -q "$field" || fail "all-time missing $field: $alltime"
done
wide_p75=$(echo "$wide" | sed 's/.*"p75":"\([^"]*\)".*/\1/')
view_p75=$(echo "$alltime" | sed 's/.*"p75":"\([^"]*\)".*/\1/')
[ "$wide_p75" = "$view_p75" ] || fail "windowed p75 ($wide_p75) != view p75 ($view_p75)"

echo "==> Case 14: the window is clamped rather than trusted"
# Far past the 30-day TTL. Clamped, so it still answers instead of erroring.
huge=$(read_api "/api/v1/product?project=e2e&since_hours=999999")
echo "$huge" | grep -q '"product":' || fail "an over-long window should clamp, not fail: $huge"

echo "==> Case 15: the applied schema has production's shape, not a single-node stand-in"
# Names alone are not enough. The old harness created plain MergeTree tables
# called *_distributed, so every assertion about "the distributed table" passed
# while ENGINE = Distributed was never executed at all.
for t in errors perf events; do
    engine=$(ch "SELECT engine FROM system.tables WHERE database='telemetry' AND name='${t}_raw'")
    [ "$engine" = "ReplicatedMergeTree" ] || fail "telemetry.${t}_raw is $engine, expected ReplicatedMergeTree"
    engine=$(ch "SELECT engine FROM system.tables WHERE database='telemetry' AND name='${t}_distributed'")
    [ "$engine" = "Distributed" ] || fail "telemetry.${t}_distributed is $engine, expected Distributed"
done

# And the fan-out is real: rows written through the Distributed table have to be
# reachable from a shard that did not store them.
ch "INSERT INTO telemetry.errors_distributed (project, fingerprint, message)
    VALUES ('shard','a','one'), ('shard','b','two'), ('shard','c','three'),
           ('shard','d','four'), ('shard','e','five')" >/dev/null
sleep 2
total=$(ch "SELECT count() FROM telemetry.errors_distributed WHERE project='shard'")
local_rows=$(ch "SELECT count() FROM telemetry.errors_raw WHERE project='shard'")
[ "$total" = "5" ] || fail "the Distributed table should see all 5 rows, saw $total"
[ "$local_rows" -lt "$total" ] || fail "all $total rows landed on one shard -- the sharding key is not distributing"

echo "==> Case 16: the ingest user's privileges are what let the schema apply"
# The regression this pins: CREATE TABLE ... ENGINE = Distributed needs the
# global REMOTE grant, which GRANT ALL ON telemetry.* does not contain. Without
# it the setup job fails on its fourth statement, which is what wedged the
# metrics app for 23 days. ClickHouse reports it as a missing TABLE ENGINE
# grant, so the assertion is on the failure itself and not on its wording.
ch "REVOKE REMOTE ON *.* FROM kbve_ingest ON CLUSTER 'cluster'" >/dev/null
ch "DROP TABLE telemetry.errors_distributed ON CLUSTER 'cluster' SYNC" >/dev/null

if run_setup >/dev/null 2>&1; then
    fail "the setup script created a Distributed table without the REMOTE grant -- this test no longer pins anything"
fi
echo "    setup correctly failed without REMOTE"

ch "GRANT REMOTE ON *.* TO kbve_ingest ON CLUSTER 'cluster'" >/dev/null
run_setup >/dev/null || fail "the setup script still fails once REMOTE is restored"
engine=$(ch "SELECT engine FROM system.tables WHERE database='telemetry' AND name='errors_distributed'")
[ "$engine" = "Distributed" ] || fail "errors_distributed did not come back after REMOTE was restored"

PASS=1
echo "==> PASS: three lenses, cluster-shaped schema, ingest-user RBAC, recovery, reads and windows"
[ "$PASS" = "1" ]

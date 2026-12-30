# metrics e2e

Black-box end-to-end test for the telemetry ingest: a real two-shard ClickHouse
cluster, the production schema and grant scripts, and the metrics binary built
from source, driven through the public HTTP surface.

## Why it is shaped like this

The harness used to run one ClickHouse node against a purpose-built
single-node schema, because a lone node has no cluster and no replicas. That
made three things untestable, and all three failed in production while the
suite was green:

| Production | Old harness |
| --- | --- |
| `ReplicatedMergeTree` + `Distributed` `ON CLUSTER 'cluster'` | plain `MergeTree` named `*_distributed` |
| `kbve_ingest`, a SQL user holding only what the grants job gives it | an XML-defined user holding every privilege implicitly |
| a shell script run by an Argo hook | a `.sql` file loaded by `initdb.d` |

`CREATE TABLE ... ENGINE = Distributed` needs the global `REMOTE` privilege.
The old harness never executed that statement, and its user would have been
allowed to anyway. The production job failed on it for 23 days.

So: two shards, an embedded keeper, the ingest user created with production's
privilege model, and the production scripts themselves — extracted from their
ConfigMaps by `extract-scripts.sh`, byte for byte, so there is no second copy
to drift.

## What it checks

16 cases. Beyond the three ingest lenses (errors, perf, product) and their
sanitization, normalization, rollup views and windowed reads:

- **Case 6** — every table and view the canonical schema defines exists
- **Case 7–8** — recovery drill: the database is dropped across the cluster and
  rebuilt by re-running the production setup job, and readiness tracks both
  directions
- **Case 15** — the applied schema has production's *shape*: `ReplicatedMergeTree`
  and `Distributed` engines, and rows written through the Distributed table are
  readable from a shard that did not store them
- **Case 16** — the `REMOTE` grant is what lets the schema apply: revoke it, and
  the production setup script must fail; restore it, and it must succeed

Case 16 is the regression test for the outage. If someone drops `REMOTE` from
`ch-ingest-grants-job.yaml`, this fails instead of production.

## Run locally

```bash
services/metrics/e2e/run.sh
```

Requires `docker compose`, `curl` and `openssl`. The script brings up the
cluster, extracts and runs the production grant and schema scripts, builds and
starts metrics, runs the assertions, and tears everything down.

## Schema source

`schemas/clickhouse/schema/telemetry.sql` is the only hand-written copy of the
DDL. `packages/data/codegen/gen-ch-telemetry.mjs` generates the production setup
job from it, and CI gates drift with `--check`. There is no separate e2e schema
any more — the harness applies the generated production script.

## CI

`.github/workflows/ci-e2e.yml` runs `metrics-e2e` weekly (Mondays 06:00 UTC) and
on `workflow_dispatch`.

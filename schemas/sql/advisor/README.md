# advisor — Supabase's database linter, vendored

`splinter.sql` is [supabase/splinter](https://github.com/supabase/splinter)'s
`splinter.sql`, the query behind the Supabase dashboard's Security and
Performance Advisors, copied unchanged from commit
`cc529aa9d3eeffd2e64576c7591e60b22abd205c` (2026-11-17). It is under the
PostgreSQL License; see `LICENSE`.

## How it runs

The `supabase-advisor` CronJob in kilobase
(`kube/kilobase/manifests/supabase-advisor.yaml`) runs it every six hours at
:17 UTC as `advisor_reader` (CNPG managed role, `pg_read_all_stats`, plus the
storage grant from dbmate `20261119200000_advisor_reader`) and inserts every
row into ClickHouse `advisor.lints`
(`kube/clickhouse/manifests/advisor-ch-setup-job.yaml`, 365-day TTL).

`met advisor` (`kube/metrics/manifests/metrics-advisor-cronjob.yaml`) posts the day's appeared/cleared lints to one rolling GitLab issue.

`render.sh` wraps the query for that run and prints the ConfigMap
`kube/kilobase/manifests/supabase-advisor-sql.yaml`:

- a `READ ONLY` transaction, rolled back at the end;
- `set local pgrst.db_schemas` from the psql variable `schemas`, which the
  CronJob sets to PostgREST's exposed schemas — the security lints only look
  at those, so the list there has to follow `PGRST_DB_SCHEMAS`;
- the final query as `row_to_json`, one JSON object per line, with `run_at`
  (transaction start, UTC) added and `metadata` as text.

`moon run sql:advisor-sync` fails while the ConfigMap differs from what
`render.sh` prints.

Known blind spot: `table_bloat` reads `pg_stats`, which only shows tables the
caller can `SELECT`. `advisor_reader` reads no table data, so that lint never
fires here.

## Our own lint

`kbve.sql` is ours, in splinter's columns: `superuser_definer_function_public`
names every `SECURITY DEFINER` function that a superuser owns and PUBLIC may
execute, in any schema, extensions included. Exceptions are in its `allowed`
list, each with a reason. `render.sh` adds it to splinter's query, so production
is checked with the same schedule, and `mirror-check.sh` (part of
`moon run sql:test-changed`) fails when the migrations leave one open.

## Refreshing

```bash
curl -fsSL https://raw.githubusercontent.com/supabase/splinter/<sha>/splinter.sql -o schemas/sql/advisor/splinter.sql
schemas/sql/advisor/render.sh > kube/kilobase/manifests/supabase-advisor-sql.yaml
```

Update the commit above. Read the diff for new relations outside
`pg_catalog`: a lint that reads a table needs a grant for `advisor_reader`, or
the whole run fails with `permission denied`. `render.sh` fails if the query
no longer opens on a line that is only `(`.

Check it on the local replica as a role holding only `pg_read_all_stats`:

```bash
psql "$URL" -X -q -At -v ON_ERROR_STOP=1 \
  -v schemas=public,storage,tracker,profile,rentearth,meme,discordsh,forum,mc,gh,authz,workflows \
  -f advisor.sql   # the advisor.sql key of the rendered ConfigMap
```

## Queries

Latest run, by level and category:

```sql
SELECT level, arrayJoin(categories) AS category, count() AS lints
FROM advisor.lints
WHERE run_at = (SELECT max(run_at) FROM advisor.lints)
GROUP BY level, category
ORDER BY level, category;
```

Lints that appeared or cleared between the last two runs:

```sql
WITH runs AS (SELECT groupArray(2)(run_at) AS r
              FROM (SELECT DISTINCT run_at FROM advisor.lints ORDER BY run_at DESC))
SELECT
    if(has(groupArray(run_at), (SELECT r[1] FROM runs)), 'appeared', 'cleared') AS change,
    any(name) AS lint, any(level) AS level, cache_key, any(detail) AS detail
FROM advisor.lints
WHERE run_at IN (SELECT arrayJoin(r) FROM runs)
GROUP BY cache_key
HAVING count() = 1
ORDER BY change, lint, cache_key;
```

A run with no findings writes no rows, so it does not count as a run here.

First and last time each current lint was seen:

```sql
SELECT name, level, cache_key, min(run_at) AS first_seen, max(run_at) AS last_seen
FROM advisor.lints
GROUP BY name, level, cache_key
HAVING last_seen = (SELECT max(run_at) FROM advisor.lints)
ORDER BY first_seen;
```

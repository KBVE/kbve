# sql-drift-check: production parity on a schedule

Status: superseded 2026-11-30. The drift check runs as step 4 of the weekly
restore drill (`kube/kilobase/manifests/backup-restore-test.yaml`, Sundays
04:00 UTC), and the design below was removed (28a06f4bc, migration
20261130165201).

## What runs now

1. The drill builds its test cluster from the live `supabase-cluster` spec and
   restores the S3 backup; its health checks alone decide the drill's result.
2. It runs `prod-parity.sql` (ConfigMap `sql-drift-sql`, rendered by
   `drift-render.sh`) as postgres on the restored copy and reads its applied
   versions.
3. It starts pod `sql-drift-replica` (`sql-drift-replica.yaml`): a sparse clone
   of `main`'s `schemas/sql` with the `gitlab-repo-read-token` deploy token,
   the compose replica as init and sidecar containers, then dbmate with only
   the restored versions (the 48 in `supabase-image-versions.txt` skipped).
4. It diffs the two fingerprints minus `prod-parity-ignore.txt`.
5. The replica's `report` container keeps one GitLab issue
   (`sql-drift-issue.yaml`, marker `sql-drift: prod`): opened on drift or a
   check that cannot finish, a note only when the difference changes, a
   reopen if it returns after closing. Dry run (`SQL_DRIFT_ISSUE_DRY_RUN=1`)
   until a few weekly runs are read.

The drill pod reaches only the API server; the replica pod reaches only DNS
and HTTPS out, has no Kubernetes token, and accepts nothing.

The rest of this page is the retired standby design, kept for its reasoning.

## Where things stand

- `schemas/sql/dbmate/prod-parity.sh` takes the production half with
  `kubectl exec` into a standby, peer auth as `postgres` (superuser). RBAC
  cannot scope `pods/exec` to one pod, so a scheduled credential would be
  superuser on the primary.
- The replica half needs docker (`mirror-check.sh --keep`,
  `kilobase-docker-compose.yml`). Cluster runners have none; the Air runner
  (`macos, arm64`, OrbStack) does.
- The Air already reaches the kube API over WireGuard: the node's wg0 is live,
  Air is 10.10.0.2, and `tools/backup/kubeconfig.sh` points at
  `https://10.10.0.1:6443`. What wg0 does not carry is Postgres: there is no
  route from the Air to pod or Service IPs.
- Precedent for a read-only DB login run from a CronJob: `advisor_reader`
  (`kube/kilobase/manifests/supabase-advisor.yaml`). The password comes from an
  ESO `Password` generator (`advisor-reader-db-password.yaml`), CNPG sets it
  through `spec.managed.roles`, and migration `20261119200000_advisor_reader`
  creates the role `NOLOGIN` if it is missing and makes the grants. Note that
  advisor connects to `kilobase-rw`; this check must not.

## Options

**(A) CronJob in kilobase takes the fingerprint; the Air builds the replica and diffs.**
A CronJob connects to `kilobase-ro` as a new role, `drift_reader`. It writes
the facts, gzipped, plus the applied migration versions to one ConfigMap. A
scheduled Air job reads that ConfigMap with a kubeconfig that can only `get`
that one object, builds the replica, and diffs. Nothing new crosses the
network: the Air uses the API path the backup tool already uses, and only a pod in
the cluster holds the DB password.

**(B) The Air connects to a standby over wg0.** This needs a Postgres
endpoint on wg0, such as a NodePort bound to 10.10.0.1 or pod CIDR routes in
the Air's AllowedIPs. The password would then live on a laptop, and no Cilium
egress policy can hold the Air to replicas. It opens a DB port beyond the
cluster for one daily check. Rejected.

**(C1) Everything in the cluster.** Run the kilobase image as a plain container
in a Job, without docker. That means rewriting the compose stack (bootstrap,
`cluster-config.py` output, the `gotrue-migrate` sidecar) as a pod spec: a
second definition of the replica that can drift from the first. It also puts
the replica build on the single node, which the Air exists to relieve.
Rejected.

**(C2) The Air uses `pods/portforward` or the service proxy.** Port-forward
arrives on 127.0.0.1 inside the pod, and `pg_hba` has `host all all
127.0.0.1/32 trust`, so it is superuser without a password. The service proxy
speaks HTTP only. Never grant `pods/portforward` in kilobase.

**Recommendation: (A).** One improvement makes it better than today's manual
run. The CronJob also records `dbmate.schema_migrations`, and the Air builds
the replica from only the versions production has applied. A merged migration
waiting on the manual `dbmate-up` is then not drift, so there is no
expected-diff window to tolerate.

## The role: `drift_reader`

Attributes in `managed.roles` (`kube/kilobase/manifests/postgres-cluster.yaml`),
copied from `advisor_reader`: `login: true`, superuser/createdb/createrole/
bypassrls/replication all `false`, `inherit: true`, `connectionLimit: 2`, no
`inRoles`, `passwordSecret: {name: drift-reader-db-password}`.

What `prod-parity.sql` needs, checked query by query:

- `pg_proc`, `pg_class`, `pg_attribute`, `pg_attrdef`, `pg_index`,
  `pg_constraint`, `pg_policy`, `pg_trigger`, `pg_type`, `pg_enum`,
  `pg_namespace`, `pg_description`, `pg_default_acl` and `pg_roles` are
  readable by PUBLIC.
- `pg_get_functiondef`, `pg_get_viewdef`, `pg_get_indexdef`,
  `pg_get_constraintdef`, `pg_get_triggerdef`, `pg_get_expr`, `acldefault` and
  `pg_get_userbyid` check no privilege on the object.
- No table or schema grant is needed for any of that.
- The exception is **`cron.job`**. pg_cron puts RLS on it
  (`username = current_user`), so `drift_reader` would see zero rows, or be
  refused USAGE on `cron`. Either way prod would look like it has no cron
  jobs. The fix is a definer function, below.

The migration is `dbmate new drift_reader`, written in the same shape as
`20261119200000_advisor_reader`:

```sql
-- create the role NOLOGIN if it is missing (CNPG owns LOGIN and the password)
ALTER ROLE drift_reader SET default_transaction_read_only = on;
ALTER ROLE drift_reader SET statement_timeout = '2min';
GRANT USAGE ON SCHEMA dbmate TO drift_reader;
GRANT SELECT (version) ON dbmate.schema_migrations TO drift_reader;
CREATE FUNCTION dbmate.drift_cron_jobs()
  RETURNS TABLE (jobname text, schedule text, command_md5 text)
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = ''
  AS $$ SELECT jobname, schedule, md5(command) FROM cron.job $$;
-- dbmate is exempt from the 20261126234129 default revoke, so say it here
REVOKE ALL ON FUNCTION dbmate.drift_cron_jobs() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION dbmate.drift_cron_jobs() TO drift_reader;
```

The `cron` line of `prod-parity.sql` changes to read
`dbmate.drift_cron_jobs()`, so the manual run and the local replica use the
same path. Owner `postgres`, which the migration runs as, bypasses RLS.

The password works like advisor's: `kube/kilobase/manifests/drift-reader-db-password.yaml`,
an ESO `Password` plus an `ExternalSecret` with `refreshPolicy: CreatedOnce`,
the `cnpg.io/reload` label, and keys `username`/`password`. No sealed secret,
and no human ever sees it.

How it is kept to standbys. CNPG writes one `pg_hba` for every instance, so
hba cannot tell primary from replica. Four layers, strongest first:

1. **Cilium egress** (`kube/kilobase/manifests/sql-drift-networkpolicy.yaml`).
   The CronJob pod, the only holder of the password, may reach
   `cnpg.io/cluster=supabase-cluster, cnpg.io/instanceRole=replica` on 5432,
   plus the kube-apiserver entity and kube-dns, as in
   `cronjob-networkpolicy.yaml`. Cilium judges Service traffic by backend
   identity, so a primary behind `kilobase-ro` during a switchover is dropped.
2. **libpq `target_session_attrs=standby`** in the connection, which refuses a
   server not in hot standby. The query also asserts `pg_is_in_recovery()` and
   writes it into the ConfigMap.
3. **No privileges**: on a primary the role can do no more than PUBLIC, the
   same exposure `advisor_reader` has on `-rw` today.
4. `default_transaction_read_only = on`. It can be overridden by the session,
   so it guards against mistakes, not attacks.

A PG17 login event trigger could refuse `drift_reader` on a primary
server-side. It is left out: a faulty login trigger locks out every role.

## The in-cluster half

| File | What |
| --- | --- |
| `kube/kilobase/manifests/sql-drift.yaml` | CronJob `sql-drift-fingerprint` (`41 5 * * *` UTC, `concurrencyPolicy: Forbid`, `backoffLimit: 1`), init container `postgres:17.10-alpine` running the SQL as `drift_reader` against `kilobase-ro.kilobase.svc` (`PGSSLMODE=require`, `PGTARGETSESSIONATTRS=standby`), main container `registry.gitlab.com/kbve/workspace/kubectl:0.1.15` doing `kubectl patch --type merge` with a patch the init container wrote (`binaryData` `facts.txt.gz`, `versions.txt`; `data` `taken-at`, `in-recovery`, `facts`). A merge patch keeps Argo's labels, which `replace` would drop. The API token is projected into the writer only; SA `sql-drift-writer`; Role `get, patch` on `configmaps` `resourceNames: [sql-drift-fingerprint]`; the empty ConfigMap itself, so the patch has something to patch |
| `kube/kilobase/manifests/sql-drift-sql.yaml` | generated ConfigMap carrying the query, as `supabase-advisor-sql.yaml` is |
| `schemas/sql/dbmate/drift-render.sh` | prints that ConfigMap from `prod-parity.sql`, wrapped in `BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY`, with `\o versions.txt` for `SELECT version FROM dbmate.schema_migrations` and `\o facts.txt` for the fingerprint. One snapshot covers both, so a `dbmate-up` mid-run cannot split them |
| `schemas/sql/moon.yml` | `drift-sync` task: `drift-render.sh \| diff -u kube/kilobase/manifests/sql-drift-sql.yaml -`, like `advisor-sync` |
| `kube/kilobase/manifests/sql-drift-networkpolicy.yaml` | the Cilium egress above |
| `kube/kilobase/manifests/sql-drift-reader-rbac.yaml` | SA `sql-drift-reader`, its `kubernetes.io/service-account-token` Secret, Role `get` on `configmaps` `resourceNames: [sql-drift-fingerprint]`, RoleBinding. Nothing else |
| `kube/kilobase/application.yaml` | `ignoreDifferences` on ConfigMap `sql-drift-fingerprint` `/data` and `/binaryData`, so Argo does not empty it |
| `kube/kilobase/manifests/sql-drift-alert.yaml` | PrometheusRule (`release: monitoring` label) on kube-state-metrics: the last `sql-drift-fingerprint` Job failed |

Size: today's `prod.txt` is 526 KB against the ConfigMap's 1 MiB cap. Stored
gzipped as `binaryData`, which leaves years of room.

The CronJob writes raw facts. The ignore list (`prod-parity-ignore.txt`) is
applied on the Air from the checked-out commit, so changing it needs no Argo
sync.

## The Air half

| File | What |
| --- | --- |
| `schemas/sql/dbmate/replica.sh` | `down` and `ready` lifted out of `mirror-check.sh`, sourced by both, plus `up <project> <port> <migrations-dir>` |
| `schemas/sql/dbmate/drift-check.sh` | 1. `kubectl get cm sql-drift-fingerprint`, then check `taken-at` is under 48h old and `in_recovery=t`. 2. Compare `versions.txt` with the migration filenames: versions applied but absent from the repo **fail** (applied from a branch or by hand); versions in the repo but not applied are printed as `PENDING n` and skipped. 3. Copy the applied subset to a temp dir and bring one replica up from it. 4. `PROD_TXT=facts.txt ./prod-parity.sh mirror-drift-postgres-1` |
| `schemas/sql/dbmate/prod-parity.sh` | if `PROD_TXT` is set, read the prod facts from that file instead of `kubectl exec`. Ignore, sort and diff stay in one place. Humans can use the ConfigMap too and stop needing exec |
| `schemas/sql/ci.yml` | job `sql-drift`: stage `check`, tags `macos, arm64`, `resource_group: macbook-air`, rule `$CI_PIPELINE_SOURCE == 'schedule' && $SQL_DRIFT == 'due' && $CI_COMMIT_BRANCH == $CI_DEFAULT_BRANCH`. `before_script`: pinned kubectl (`KUBECTL_VERSION`/`KUBECTL_SHA256` and `~/.cache/kbve`, as in `tools/backup/ci.yml`), pinned dbmate darwin-arm64 binary by sha256 the same way, per-job `DOCKER_CONFIG` logged into `$CI_REGISTRY` with `CI_JOB_TOKEN` (as `.air-build`) to pull the kilobase image, and `test -s "$SQL_DRIFT_KUBECONFIG"`. `after_script`: `docker compose -p mirror-drift down -v`. Artifacts: `.prod-parity/{prod,local,diff}.txt`, 30 days |
| `tools/backup/kubeconfig.sh` | take `NS`, `SECRET` and `SA` (not `USER`, which every shell sets) from the environment, with today's values as defaults, so one script makes both kubeconfigs |

## Surfacing, frequency, window

- **Drift fails the scheduled pipeline.** GitLab emails the schedule's owner on
  a failed pipeline and again when it is fixed. The job log prints the
  `count kind schema` summary `prod-parity.sh` already prints. `diff.txt` is
  the artifact. Fixing it means either a migration that matches production, or
  a line in `prod-parity-ignore.txt` with its reason.
- **A missing fingerprint fails too.** If the CronJob failed or is more than
  48h old, the job fails, and the in-cluster PrometheusRule alerts on the
  CronJob itself.
- **Gap: the Air never running.** A pending job sends no mail. Phase 2: the job
  pushes `sql_drift_facts_differing` and `sql_drift_last_success_timestamp` to
  the Pushgateway through the apiserver service proxy, with a Role scoped like
  the backup tool's `backup-host-push` in `kube/monitoring`. A `SqlDriftStale` alert
  fires after 72h. Not needed for phase 1.
- **Frequency: daily.** CronJob at 05:41 UTC, Air schedule at 06:23 UTC. Drift
  comes from hand edits in Studio or psql and from migrations edited after they
  were applied, both rare, so a 24h detection bound is enough. The Air run is
  one replica build, the slow part (amd64 image under Rosetta), estimated 5 to
  10 min.
- **Window: none.** The replica is built from production's applied versions,
  so a merge waiting on `dbmate-up` shows as `PENDING`, not as drift. Optional:
  fail if a version has been pending for more than 7 days, using commit dates,
  which would catch a `dbmate-up` nobody pressed.

## Owner steps

1. Approve `dbmate-up` for the `drift_reader` migration. It creates the role
   `NOLOGIN` either way, so the order against step 2 does not matter.
2. Let Argo sync kilobase: managed role, ESO password, CronJob, RBAC, policy.
   Trigger the CronJob once with
   `kubectl create job --from=cronjob/sql-drift-fingerprint sql-drift-first`.
3. One-time acceptance: run today's `prod-parity.sh` by hand and check its
   `prod.txt` equals the gunzipped `facts.txt` line for line. This proves the
   role sees what `postgres` sees.
4. `NS=kilobase SECRET=sql-drift-reader-token SA=sql-drift-reader sh tools/backup/kubeconfig.sh > "$TMPDIR/sql-drift.kubeconfig"`,
   then store the output as the protected **file** CI variable
   `SQL_DRIFT_KUBECONFIG` and delete the local copy.
5. Create a pipeline schedule on `main`: daily 06:23 UTC, variable
   `SQL_DRIFT=due`, owned by the person who should get the failure mail.

## Effort

About 1 to 1.5 days for an agent, plus 15 minutes of owner time:

| Work | Size |
| --- | --- |
| migration, managed role, ESO password | S, copied from advisor |
| CronJob, render script, sync task, RBAC, policy, alert | M |
| `replica.sh` split, `drift-check.sh`, `PROD_TXT`, CI job | M |
| first-run triage of whatever real drift turns up | S to M |

## Risks

- `cron.job` visibility is the one place the role differs from superuser. If
  acceptance step 3 shows any other difference, fix it before scheduling.
- The ConfigMap holds schema text: policy expressions, column defaults, and
  md5s of function bodies. It holds no secrets, and only `sql-drift-reader` and
  kilobase admins can read it.
- The service-account token is legacy and does not expire, as the backup tool's is.
  Rotate by deleting the Secret and redoing step 4.

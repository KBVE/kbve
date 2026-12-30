# services/kilobase

The Postgres image. `supabase/postgres` plus four extensions:

| extension | what it is | built from |
| --- | --- | --- |
| `kilobase` | this crate — pgrx functions the services call in SQL (email and GitHub-username extraction, durable job helpers) | `src/` |
| `pg_failover_slots` | replication slot failover, which vanilla supabase does not ship and CNPG needs | EnterpriseDB `v1.2.0`, at build time |
| `pg_durable` | durable background jobs, upstream unmodified at its own pinned pgrx (0.16.1) | `v0.2.8` |
| `vchord` | VectorChord: `vchordrq` and `vchordg` indexes over pgvector's types, upstream unmodified at its own pinned pgrx (0.17.0); AGPLv3 / ELv2 | `1.1.1` |

It also replaces the base's `pg_cron` library, 1.6.4, with `v1.6.8`. 1.6.4 can
miss a change to `cron.job` when a large commit overruns Postgres'
invalidation queue, and then keeps running deleted jobs and never starts new
ones (#497). Only `pg_cron.so` is replaced: upstream changed no SQL between the
two, so the control file and `pg_extension` still say 1.6.4. To see which
library a server has loaded, look for a setting only the new one has:

```sql
SELECT count(*) FROM pg_settings WHERE name = 'cron.match_dom_and_dow';  -- 1 on 1.6.8, 0 on 1.6.4
```

Drop the replacement when the base ships 1.6.8 or newer.

CNPG runs the result as `supabase-cluster` in the `kilobase` namespace, and
`schemas/sql` smoke-tests every migration against it — it is the only locally
runnable parity test for the live cluster.

## Postgres major

`PG_MAJOR` and `SUPABASE_BASE` are build args, so moving majors is two values
rather than a dozen edits — every dev package, pgrx flag, feature name and
output path derives from `PG_MAJOR`, in both this image and the test one.

PG18 is not reachable yet, and the only thing standing in the way is the base
image. The extensions are ready: kilobase declares `pg18` against pgrx 0.19.2,
pg_durable v0.2.8 declares it, and pg_failover_slots added PostgreSQL 18 in
v1.2.0 (which is what this now builds). But supabase/postgres has published no
18 image — its PG18 pull request, supabase/postgres#2051, is open against
`develop` and has not moved since 2026-05-22, and there is no `18.*` tag in its
releases, its git tags, or on Docker Hub.

When one ships:

```bash
docker buildx build --build-arg PG_MAJOR=18 \
    --build-arg SUPABASE_BASE=supabase/postgres:18.x.y.z \
    -f services/kilobase/Dockerfile -t ... services/kilobase
```

Building supabase's own `Dockerfile-18` from that unmerged branch is the other
way there. It means owning a fork of their nix-based image build and running
unmerged code as the production database, which is a larger decision than a
version bump.

## What the base changed, and what the image puts back

Two things moved between `supabase/postgres:17.4.1.069` (what the cluster runs)
and `17.6.1.173`, and either one would have failed the rollout:

- **The postgres uid.** Upstream moved its users down by one: postgres
  `101:102 → 100:101`, wal-g `102:103 → 101:102`. The cluster pins
  `postgresUID: 101` / `postgresGID: 102`, those are immutable on an existing
  CNPG cluster, and every pod runs as 101 on a volume owned that way. The final
  stage moves wal-g back to `102:103` and postgres back to `101:102`, and the
  build refuses to finish if anything is still owned by the old ids. That is
  what keeps this an in-place rolling update instead of a new cluster and a
  data migration.
- **Where libpq lives.** `pg_failover_slots` links against libpq, and the base
  runs postgres under nix's glibc, whose loader searches RUNPATH and the store
  and nothing else. A probe stage records the base's `pg_config --libdir` and
  the builder links `pg_failover_slots` with it as RUNPATH.

`moon run kilobase:check-cnpg-shape` starts the image the way the cluster does
and asserts both, plus the extension and the durable runtime. The compose
harness (`image-e2e`) passed while both were broken; run the shape check before
any publish.

## Rolling it out

Same major, so CNPG treats it as an image update: replicas restart on the new
image first, then the primary switches over. It takes two changes to
`kube/kilobase/manifests/postgres-cluster.yaml`, because CNPG refuses an
`imageName` change and a `postgresql.parameters` change in the same update
("Can't change image name and configuration at the same time"):

1. **Image and preload.** `imageName` → the published tag, and `pg_durable`
   added to `shared_preload_libraries`. The running image has no
   `pg_durable.so`, so the preload cannot land before the image does; the
   preload list is not a parameter, so CNPG takes the two together. With no
   `pg_durable.*` settings the server runs normally and the durable runtime
   stays idle -- `cnpg_shape_check.sh` without its two `-c pg_durable` flags is
   that state.
2. **Settings.** `pg_durable.worker_role: supabase_admin`,
   `pg_durable.enable_superuser_instances: "on"`, and `pg_durable.database` /
   `kilobase.database` naming the database the extension is created in. All
   are postmaster settings, so this is a second rolling restart.

Between the two, the base bump leaves some extensions with no upgrade path
from what the old image installed. On 17.4.1.069 -> 17.6.1.178 that was
`wrappers` (bound to `wrappers-0.5.3`, which the new image does not ship) and
`pg_graphql`; both are dropped and recreated, and `pg_cron` / `pg_net` take an
`ALTER EXTENSION UPDATE`, on the primary once it runs the new image.

`scripts/upgrade_rehearsal.sh` collects the live cluster's facts read-only,
verifies the candidate image against them, and rehearses `ALTER EXTENSION
UPDATE` on a schema dump. The dump is restored into the new image, so it
installs the new image's versions and cannot show a missing upgrade path:
check `pg_extension_update_paths` from the live versions for that. Run it
before the manifest change.

### pg_cron 1.6.4 to 1.6.8

An image change only: `pg_cron` is already in `shared_preload_libraries`, and
no `ALTER EXTENSION` or migration goes with it.

1. **Publish.** Bump `version.toml` to the next `-N`; CI builds and pushes it.
2. **Roll.** Set the new tag in one commit in
   `kube/kilobase/manifests/postgres-cluster.yaml`,
   `kube/kilobase/manifests/sql-drift-replica.yaml` and
   `schemas/sql/dbmate/kilobase-docker-compose.yml`. Change nothing under
   `postgresql:` in it. Argo CD syncs it, so merging it is the rollout:
   replicas restart first, then the primary switches over on its own. Have a
   recent backup, and let no migration run during it. A cron run due during the
   switchover is skipped, not made up.
3. **The old primary.** CNPG first demotes it in place, still on the old image.
   Both images carry a `pg_cron.so`, so it starts; the crash loop seen when
   vchord was added to the preload list needs a library the old image lacks.
   CNPG then recreates it on the new image. If it stays on the old tag, delete
   its pod. If it fails with `requested timeline N does not contain minimum
   recovery point`, it has to be cloned again: delete its PVC, then the pod.
4. **A replica left on the old image.** It streams normally, since the library
   writes nothing different to disk or WAL, and it runs no jobs, since the
   launcher starts only once recovery ends. If it is promoted, the 1.6.4 bug is
   back. So check every instance, not only the primary.
5. **Check.** All three pods are on the new tag, the query above gives 1 on
   each, `pg_stat_replication` on the primary lists both replicas as
   `streaming`, and `cron.job_run_details` shows new rows only for jobs that are
   in `cron.job`. The new primary's launcher reads the whole job table when it
   starts, so this also clears a list that was already stale.
6. **The way back.** Set the old tag again in the same three files. It is the
   same rollout with another switchover, and there is nothing to undo in the
   database. From then on, after a large migration that changes a cron job, run
   `SELECT cron.alter_job(<jobid>, active := true)` on a job that is already
   active; that makes 1.6.4 read its table again. Remove any
   `cron.match_dom_and_dow` setting first, in its own change; nothing sets it
   today.

## Versioning

`version.toml` holds the supabase/postgres build this image is made from —
`17.6.1.178`, four parts — and that one string is three things: the tag the
image publishes under, the `SUPABASE_BASE` build arg (`supabase/postgres:$VERSION`),
and the `PG_MAJOR` (its first component). CI and `moon run kilobase:container`
both derive all three from it, so the image cannot be tagged as one base and
built from another.

A base bump with no source change is therefore still a version bump, which is
what triggers a publish. A change to the extensions on the same base takes a
`-N` suffix (`17.6.1.178-1`); everything before the `-` is the base tag. The extension crate's `Cargo.toml` stays semver
(`17.6.1`) because cargo will not take four parts; `kilobase.control` follows
it.

Once `17.6.1` is installed anywhere, every later extension version must ship a
`kilobase--17.6.1--<next>.sql` upgrade script, or the only path forward is
`DROP EXTENSION` — which takes the extension's tables with it.

## Publishing

`services/kilobase/ci.yml`. A push to `main` that changes `version.toml`
builds and publishes `$VERSION` and `latest`; any other change to the project
leaves a manual job. The registry refuses a tag it already holds.

The CI runner has no Docker daemon, so the checks that need one —
`image-e2e`, `e2e`, `check-cnpg-shape` — do not run there. They are the
pre-publish gate on a workstation: bump `version.toml`, run all three, then
push the bump.

## Not in the cargo workspace

Compiling this needs `postgresql-server-dev-17`, `cargo-pgrx` and
`cargo pgrx init` before cargo can generate bindings at all — without them
pgrx-bindgen fails with "Unable to generate bindings for pg17", which reads as a
broken crate rather than a missing toolchain. The root `Cargo.toml` excludes it
so `cargo check --workspace` stays runnable without a Postgres toolchain, and
the image build installs what it needs itself.

To work on the extension directly:

```bash
cargo install cargo-pgrx --version '=0.19.2' --locked
cargo pgrx init --pg17=$(which pg_config)
moon run kilobase:pgrx        # psql against a pgrx-managed instance
cargo build                   # in services/kilobase, once the above works
```

## Tasks

| task | what it does |
| --- | --- |
| `container` | builds the image and loads it locally |
| `container-test` | builds `Dockerfile.test`, the extension's own pg_test harness |
| `e2e` | runs that harness, writing `test-results/test-results.json` |
| `image-e2e` | starts the built image and asserts every extension loads |
| `dev-test` / `dev-unit` / `dev-results` / `dev-clean` | the `kilobase_dev.sh` wrappers |
| `local` | `cargo pgrx package` into `dist/target/kilobase` |

None of them runs in CI, which builds the image and runs `smoke.sh` on it:
`image-e2e` and `check-cnpg-shape`, against that image.

## Registry

`images.yml` publishes `ghcr.io/kbve/kbve/kilobase` once per version. The live
cluster still runs the image GitLab builds.

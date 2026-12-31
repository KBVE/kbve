---
audited: 2026-11-26
status: partial
issues: [131]
---

# Per-service Postgres roles replace the superuser URL

Tracked in [#131](https://gitlab.com/kbve/workspace/-/work_items/131).

Build plan for [platform-audit](../platform-audit/README.md) tier 1 #1 (and the
database half of #2). Research date 2026-11-18, against `supabase-cluster-8`
(primary, restarted 23:04 UTC that day), database `supabase`. Every live fact
below came from read-only `kubectl get` or catalog SQL; no secret value was read.

## What the survey found

The superuser password from `kilobase/supabase-postgres` reaches 14 places.
**Only Windmill holds a live connection as `postgres`.** At survey time every
`postgres` backend (37 of them) came from `windmill-app` and the four Windmill
worker pods. Three more consumers would connect if called (kbve-wallet, jobboard,
cube), and two more are opaque images whose source is not in the repo. The other
eight hold the URL and never use it.

| # | Consumer | Namespace / workload | Env | ExternalSecret | Uses it? | Action |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | firecracker | `firecracker/firecracker-ctl-direct` (and `-net`, 0 replicas) | `WALLET_DATABASE_URL{,_RO}` | `kube/firecracker/manifests/firecracker-net-externalsecret.yaml:47-53` | **No.** Its NetworkPolicy blocks the database, and it has written nothing in 30 days | delete |
| 2 | windmill | `windmill/windmill-app`, `windmill-workers-default` x3, `windmill-workers-native` | `DATABASE_URL` | `kube/windmill/manifests/windmill-externalsecret.yaml:52-57` | **Yes**: 37 connections, owns 199 tables | own role `windmill`, owner of the schema |
| 3 | kbve-wallet | `kbve/kbve-wallet-deployment` | `WALLET_DATABASE_URL{,_RO}`, `KBVE_PG_{RW,RO,ANY}_URL` | `kube/kbve/manifests/kbve-externalsecret.yaml:40-42,59-62` | Yes (wallet/store/referral functions, 4 tables) | `kbve_wallet` |
| 4 | jobboard | `kbve/jobboard-deployment` | `KBVE_PG_{RW,RO,ANY}_URL` | same file | Yes (`jobboard.*` DML, `staff.members`, `auth.users.email`) | `jobboard` |
| 5 | axum-kbve (legacy) | `kbve/kbve-deployment`, `ghcr.io/kbve/kbve:1.0.296` | `WALLET_DATABASE_URL{,_RO}`, `KBVE_PG_*` | same file | Unknown: no source in the repo. Its logs show WalletClient, PgCluster and LotClient (`mc` lots) all initialise | interim `kbve_legacy` |
| 6 | cryptothrone | `cryptothrone/cryptothrone-deployment` (`cryptothrone-web`, built here) | none | none (deleted) | **No.** The site serves files and mounts no Secret; the fleet manifests are gone | delete |
| 7 | arpg | fleet `arpg/arpg-server` (0 replicas); `arpg-web` does not mount it | `KBVE_PG_RW_URL`, `KBVE_PG_RO_URL` (optional); `DATABASE_URL` mounted by nothing | `kube/agones/arpg/manifests/external-secrets.yaml:59-63,77-80` | No (fleet at 0, env optional) | delete |
| 8 | edge functions | `kilobase/functions` | `SUPABASE_DB_URL{,_RO}` | `kube/functions/manifests/functions-externalsecret.yaml:20-21,38-41` | **No.** `main` forwards neither var to a worker, and no function reads it | delete |
| 9 | discordsh | `discordsh/discordsh-0`, `ghcr.io/kbve/discordsh:0.1.46` | `KBVE_PG_{RW,RO}_URL` | `kube/discordsh/manifests/discordsh-externalsecret.yaml:86-91` (user `postgres`, password from `supabase-cluster-app`) | **No.** The URL names database `postgres`, which is empty (only `public`, 0 tables) | delete |
| 10 | cube | `cube/cube-api` x2, `cube-worker` | `CUBEJS_DB_PASS` (+ `user: postgres`, `cube-values.yaml:51`) | `kube/cube/manifests/external-secret.yaml:65-68` | Yes: SELECT on `auth.users`, `mc.player` | `cube` |
| 11 | herbmail | `herbmail/*` | none: `db-url` is rendered but never mounted | `kube/herbmail/manifests/herbmail-externalsecret.yaml:40,54-57` | **No** | delete key |
| 12 | memes | `memes/memes-deployment` | none: `db-url` rendered, never mounted | `kube/memes/manifests/memes-externalsecret.yaml:40,54-57` | **No** | delete key |
| 13 | rentearth | `rentearth/axum-rentearth-deployment` | none: the pod reads `axum-rentearth-secrets`, not `supabase-shared` | `kube/rentearth/manifests/rentearth-externalsecret.yaml:40,54-57` | **No**, and no other key of that secret is read either | delete the ExternalSecret |
| 14 | GoTrue | `kilobase/supabase-auth` | `POSTGRES_PASSWORD` | direct `secretKeyRef`, `kube/auth/manifests/supabase-gotrue-auth.yaml:149-153` | **No.** GoTrue connects with `GOTRUE_DB_DATABASE_URL` (sealed `gotrue-database`), and nothing reads `POSTGRES_PASSWORD` | delete env |
| 15 | PostgREST | `kilobase/postgrest` | `PGRST_DB_URI` (user `authenticator`) | `kube/external-secrets/manifests/postgrest-external-secret.yaml:37-42` | Not the superuser, but `authenticator` uses the **same password** | own generated password |

Images have moved since the survey ([#81](https://gitlab.com/kbve/workspace/-/work_items/81)): row 5 runs
`registry.gitlab.com/kbve/workspace/kbve:1.0.296` (`kbve-deployment.yaml:46`),
and row 9 is the `discordsh-bot` StatefulSet on `discordsh-bot:0.1.49`
(`discordsh-bot-deployment.yaml:60`).

Still needs the superuser on purpose: dbmate, the CNPG superuser secret, and the
restore drill (see [Where the password is still needed](#where-the-supabase-postgres-password-is-still-needed)).

Already scoped, no work: `rows`/`rows-chuckrpg-beta` (`ows`), `stalwart`, `mail`
(`mail_discord`), `forgejo` (9436a07c).

## Live catalog, the parts the plan relies on

- `pg_stat_activity`, client backends by user and pod: `postgres` 37, all
  Windmill (app 20, native worker 8, default workers 3+3+3) plus one `psql`.
  `authenticator` 7 (PostgREST), `ows` 4, `forgejo` 2, `stalwart` 2,
  `supabase_admin` 21 (realtime 15, pg_durable 5, storage-api 1). No connections
  from kbve, jobboard, kbve-wallet, functions, cryptothrone, discordsh, cube or
  firecracker, and none through the poolers. Their pools close idle
  connections after 60 s (`crates/jedi/src/state/pg.rs:106`), so a snapshot
  proves nothing about them. The code and the network do.
- `log_connections` is off, and `pg_stat_statements` is not installed.
  `log_min_error_statement` is at its default (`error`), so a missing grant
  still logs the statement and `user_name` in the CNPG logs. That is the cutover
  signal for every role below.
- Superusers: `postgres`, `supabase_admin`. BYPASSRLS: `service_role`,
  `supabase_read_only_user`, `windmill_admin`. `postgres` is a member of
  `service_role`, `windmill_admin` and `windmill_user`, among others.
- The schemas the services touch (`wallet`, `store`, `referral`, `tracker`,
  `jobboard`, `staff`, `mc`, `windmill`) are owned by `postgres`. The wallet
  API functions are owned by `service_role` (SECURITY DEFINER, EXECUTE to
  `service_role` only), and the store functions by `store_api_owner`.
  `tracker.find_claim_identity_by_discord_id` is EXECUTE to `postgres` only.
- `wallet.{ledger,account,listing,coupon}` have FORCE RLS, and their only
  policy is `service_role_full_access TO service_role`. The `jobboard` tables
  have RLS on with **no policies**, five of them FORCE
  (`audit_log, engagements, member_applications, reports, reviews`), so today
  only a superuser or a BYPASSRLS role can read them.
- Every object in `windmill` (199 tables, 41 sequences, 484 indexes, 4 views,
  28 functions, 19 of them SECURITY DEFINER) is owned by `postgres`. Default ACLs
  in `windmill` exist only `FOR ROLE postgres`.
- `max_connections` = 200; 88 backends in use at survey time.

## Pattern for every new role

Copy forgejo (9436a07c):

1. `kube/kilobase/manifests/<svc>-db-password.yaml`: an ESO `Password`
   generator (`length: 40`, `symbols: 0`, so the URL needs no escaping) and an
   ExternalSecret with `refreshPolicy: CreatedOnce` and the
   `cnpg.io/reload: 'true'` label, exactly like
   `kube/kilobase/manifests/forgejo-db-password.yaml:8-53`.
2. `managed.roles` entry in `kube/kilobase/manifests/postgres-cluster.yaml`
   (after `:100`): `login: true`, `superuser/createdb/createrole/replication:
   false`, `bypassrls` as stated per role, `connectionLimit`, `passwordSecret`.
3. A dbmate migration that runs `CREATE ROLE <svc> NOLOGIN` if the role is
   missing (same guard as `20261002120000_mail_discord_reader.sql:25-29`, so it
   does not matter whether CNPG or dbmate runs first), followed by the grants.
   Grants stay in SQL, attributes stay in CNPG.
4. A consumer-side ExternalSecret that templates
   `postgres://<svc>:{{ .dbpassword }}@kilobase-rw…/supabase` from
   `<svc>-db-password`, modelled on `kube/rows/manifests/externalsecret.yaml:37-42`.
5. A Role in kilobase naming only `<svc>-db-password`, bound to that consumer's
   ESO service account (see [the shared Role](#what-replaces-the-shared-role)).

**Pooler:** none of these go through `supabase-cluster-pooler-rw`.
jedi sets `search_path` per session (`pg.rs:273-275`), and Windmill uses
LISTEN/NOTIFY, advisory locks and `SET ROLE`, none of which survive
transaction pooling. They connect directly, as they do today. CNPG's pooler
auth would accept the new roles anyway (auth_query via `cnpg_pooler_pgbouncer`),
so moving later is a URL change.

**Pool sizes vs `connectionLimit`:** the jedi defaults are rw 20, ro 30 and any
10 per pod (`pg.rs:97-101`). Set `KBVE_PG_{RW,RO,ANY}_MAX_SIZE` in each
deployment when its role lands, so the limit never trips under load. Also set a
distinct `KBVE_PG_APPLICATION_NAME`: today kbve-wallet, jobboard and axum-kbve
all report the default `kbve`, so no one can tell them apart in
`pg_stat_activity`.

**Generic pre-cutover check**, run as `postgres` after the migration and the
CNPG role exist, before any URL changes:

```sql
BEGIN READ ONLY;
SET LOCAL ROLE <svc>;
-- privileges, without reading rows
SELECT has_schema_privilege('<svc>', '<schema>', 'USAGE');
SELECT p.oid::regprocedure FROM pg_proc p
 WHERE p.oid::regprocedure::text ~ '^(<list>)\('
   AND NOT has_function_privilege('<svc>', p.oid, 'EXECUTE');   -- want 0 rows
SELECT * FROM <some _readonly function or table> WHERE false;      -- 42501 if missing
ROLLBACK;
```

**Generic post-cutover check:** `SELECT usename, application_name, count(*)
FROM pg_stat_activity GROUP BY 1,2` shows the new role and no `postgres` from
the pod IP. `kubectl -n kilobase logs supabase-cluster-8 | grep -c
'"user_name":"<svc>".*permission denied'` stays at 0 through a day of traffic.

## Per consumer

### 1. firecracker: delete (first, it runs user code)

- **What it does:** `services/firecracker/src/main.rs:3728` builds a
  `kbve::wallet::WalletClient` when the env is set. The wallet is called only
  for holds and settles when `FC_BILLING_ENABLED` (it is `'false'`,
  `firecracker-direct-deployment.yaml:96-97`), and for the deploy journal when
  a request carries `x-kbve-account-id` (`billing_wallet.rs:13,140-172`).
  Nothing in the repo outside firecracker sends that header.
- **Evidence it is unused:** 0 `fc-journal` log lines in the pod's 20-day life.
  `wallet.firecracker_hold` and `wallet.firecracker_deployment` show 0
  inserts. **It cannot connect anyway:** `firecracker-ctl-direct-policy`
  egress allows only DNS and `0.0.0.0/0 except 10.0.0.0/8 …`
  (`kube/firecracker/manifests/firecracker-networkpolicy.yaml:198-217`), and
  `kilobase-rw` is 10.102.204.124. `firecracker-ctl-net-policy` allows only DNS
  and WireGuard (`:148-164`). The password is in the environment of a pod whose
  guests are fenced only by that policy and `tap.rs`.
- **Change:** delete the `firecracker-supabase-secrets` ExternalSecret, its
  SecretStore and SA (`firecracker-net-externalsecret.yaml:1-53`, nothing else
  uses that store). Remove the env from
  `firecracker-direct-deployment.yaml:98-107` and
  `firecracker-net-deployment.yaml:157-166`. Drop the `firecracker` subject from
  the shared RoleBinding.
- **Risk:** none functional. `from_env` fails, and the code logs `wallet not
  configured; billing OFF` (`main.rs:3745`), the path every other deployment
  without a wallet already takes. Restart: `firecracker-ctl-direct` rollout.
- **If billing is wanted later:** role `firecracker_billing`, EXECUTE on
  `wallet.firecracker_{place_hold,settle,update_watermark,record_deployment,mark_destroyed}`
  only (all SECURITY DEFINER, owned by `service_role`), plus an egress hole to
  `kilobase-rw:5432` alone. That is a separate decision.

### 2. windmill: role `windmill`, owner of the `windmill` schema

- **What it does:** Windmill runs its own sqlx migrations
  (`windmill._sqlx_migrations`, head 20261028111747) on every upgrade and does
  DDL in `windmill`. Request handling runs under `SET ROLE windmill_user`
  (RLS-scoped) and `windmill_admin` (BYPASSRLS), which is why those NOLOGIN
  group roles exist
  (`schemas/sql/dbmate/migrations/20260707000000_windmill_schema_init.sql:13-41`).
  It also uses LISTEN/NOTIFY and advisory locks. Server and workers share one
  URL (`kube/windmill/application.yaml:39-40`) with
  `options=-csearch_path=windmill`, which sqlx needs
  (`windmill-externalsecret.yaml:29-35`).
- **Role:** `windmill` LOGIN, not superuser, no BYPASSRLS, no CREATEROLE,
  INHERIT, `inRoles: [windmill_admin, windmill_user]` (membership with SET,
  because Windmill switches roles), `connectionLimit: 80` (37 in use today with
  3+1 workers). Direct, no pooler.
- **Ownership migration** (`20261221231046_windmill_owns_its_schema.sql`, run by
  dbmate as `postgres`):
  - `ALTER SCHEMA windmill OWNER TO windmill;`
  - a `DO` loop running `ALTER {TABLE|VIEW|FUNCTION|TYPE} … OWNER TO windmill`
    over `pg_class` (relkind `r,p,v`; owned sequences follow their table),
    standalone sequences, `pg_proc` and the standalone `pg_type` entries (enum,
    domain, non-table composite) in `windmill`. Do not use `REASSIGN OWNED BY
    postgres`, which would move every schema in the database.
  - `ALTER DEFAULT PRIVILEGES FOR ROLE windmill IN SCHEMA windmill GRANT ALL ON
    TABLES, SEQUENCES TO windmill_user, windmill_admin; … GRANT EXECUTE ON
    FUNCTIONS TO windmill_user, windmill_admin;`. The existing defaults are
    `FOR ROLE postgres` and stop applying once the tables Windmill creates are
    owned by `windmill`. **This is the step most likely to be missed.** Without
    it the next Windmill migration creates tables that `windmill_user` cannot
    touch, and Windmill fails on that upgrade, not on cutover day.
  - Keep `20260730030000_windmill_rls_hardening.sql`'s revokes.
  - The 19 SECURITY DEFINER functions then run as `windmill` instead of a
    superuser. Their bodies (`rls_drift`, `enforce_policy_rls`,
    `set_session_context`, …) touch only the catalog and windmill tables, which
    an owner may do. Read each one once while writing the migration.
  - The `windmill-enforce-policy-rls` job must run as `windmill`, not
    `postgres`: a schema owner can replace the function it calls, and a
    superuser job would then run whatever a Windmill script wrote.
- **Tested** (2026-12-21) on the local replica with
  `ghcr.io/windmill-labs/windmill:1.854.2`, the version chart 4.0.303 runs. It
  booted as `postgres`, was migrated in 0.1 s with jobs running, then restarted
  as `windmill`. Workspaces, folders, a secret variable, scripts, jobs and a
  non-admin user's isolation worked, with no permission error in either log.
- **Verify before cutover:** in a read-only txn, `SET LOCAL ROLE windmill`, then
  check that every windmill table returns `has_table_privilege(...,
  'SELECT,INSERT,UPDATE,DELETE')`, that `has_schema_privilege('windmill',
  'windmill', 'CREATE')` holds, that `pg_has_role('windmill', 'windmill_admin',
  'SET')` holds, and run `SELECT 1 FROM windmill.queue WHERE false` (or
  whichever job table is current).
- **Cutover:** swap the template user in `windmill-externalsecret.yaml:52` and
  the remote key at `:54-57` to `windmill-db-password`. In
  `kube/windmill/manifests/rbac.yaml:12`, replace `supabase-postgres` with
  `windmill-db-password`. A Reloader annotation on the pods of `windmill-app`,
  `windmill-workers-default` and `windmill-workers-native`
  (`kube/windmill/application.yaml`) restarts them when the Secret changes.
  Pick a chart version whose migrations have already run (stay on 4.0.303), so
  boot applies no migration on the new role. The next chart bump is the real
  test of the default ACLs. Before each bump, grep its new migrations for
  `CREATE EXTENSION`, `ALTER SYSTEM`, `CREATE PUBLICATION`, `pg_read_file` and
  role DDL, none of which a schema owner may run.
- **Risk:** Windmill down if `SET ROLE` or a table grant is missing. That shows
  immediately as 5xx on login and failing jobs. Roll back by restoring the
  `postgres` template line, because the ownership change does not stop
  `postgres` from working. Leave the Reloader annotation in place, or nothing
  restarts the pods. What remains: workers still run user scripts holding
  a URL that can read every Windmill table, workspace keys and encrypted
  variables included. That no longer reaches the rest of the database, but it
  is the next item for #2 (NetworkPolicy on workers; Windmill agent workers
  that hold no URL).

### 3. kbve-wallet: role `kbve_wallet`

- **What it does** (`services/wallet`, `crates/kbve/src/wallet`,
  `crates/kbve/src/referral`): it calls SECURITY DEFINER functions and makes
  four direct SELECTs scoped by `auth.uid()`. It has no DDL, LISTEN, COPY or
  extensions. Caller identity goes in `request.jwt.claims` via `set_config`
  (`wallet/client.rs:56-67`, `jedi/src/state/pg.rs:448-460`).
- **Grants** (`20261120…_kbve_wallet_role.sql`):
  - USAGE on `public, wallet, store, referral, tracker, inventory, auth`.
  - EXECUTE on `wallet.service_{credit,debit,transfer,redeem_coupon,revoke_coupon,verify_balance}`,
    `wallet.proxy_ensure_user_account`, `wallet.firecracker_{my_deployments,deployment_stats}`,
    `referral.{record_click,resolve_user_target}`,
    `referral.service_{list_user_targets,enable_target,disable_target,set_default_target,get_user_stats}`,
    `public.proxy_wallet_*`, `public.proxy_market_*`, `public.proxy_inventory_list_held`,
    `public.proxy_store_*`, `store.service_*` (the 12 the crate calls),
    `tracker.find_claim_identity_by_discord_id`, `auth.uid()`.
    Checked live: `service_role` already holds every one except
    `public.proxy_store_*` (granted to `authenticated`), `store.service_*`
    (`store_api_owner` only) and the tracker function (`postgres` only). Those
    three need explicit grants, which is why this is not plain `service_role`
    membership.
  - SELECT on `wallet.ledger, wallet.account, wallet.listing, wallet.coupon`,
    plus `CREATE POLICY kbve_wallet_read … FOR SELECT TO kbve_wallet USING
    (true)` on each (FORCE RLS, `service_role`-only policies today). The code
    scopes the rows (`services/wallet/src/ledger.rs:230-235`,
    `market.rs:464`, `wallet.rs:436`).
  - No ownership, no BYPASSRLS. `connectionLimit: 40`, with
    `KBVE_PG_RW_MAX_SIZE=8`, `KBVE_PG_RO_MAX_SIZE=8`, `KBVE_PG_ANY_MAX_SIZE=4`
    and `KBVE_PG_APPLICATION_NAME=kbve-wallet` (bb8 wallet pools add 8+8,
    `wallet/client.rs:22-24`).
- **Verify:** run the generic function sweep over the list above (want 0
  rows). Then, in a read-only txn as `kbve_wallet`, set claims for a fixed test
  `sub` and call `public.proxy_wallet_get_balance_readonly()`,
  `public.proxy_store_catalog_readonly(...)`, `public.proxy_market_list_active_readonly(...)`
  and `SELECT 1 FROM wallet.ledger WHERE false`.
- **Cutover:** add `wallet-db-url{,-ro,-any}` keys built from
  `kbve-wallet-db-password` to the kbve ExternalSecret, point
  `kube/kbve/manifests/kbve-wallet-deployment.yaml:55-79` at them, and restart
  `kbve-wallet-deployment`. Leave `db-url*` in place for axum-kbve until step 5.
- **Risk:** a missing EXECUTE is a 500 on one route (store checkout, Stripe
  topup webhook, referral redirect). The Stripe webhook is the one that loses
  money silently, so run a test topup in Stripe test mode after cutover.

### 4. jobboard: role `jobboard`

- **What it does** (`apps/jobboard/server`): DML on ten `jobboard` tables
  (inserts and updates in `membership.rs` and `rest/profiles.rs`), reads on the
  rest, `SELECT permissions FROM staff.members` (`membership.rs:32`), and
  `LEFT JOIN auth.users u` for `u.email` (`membership.rs:229-235`). The only
  write to `auth.users` is dev-only (`auth.rs:88-97`). No DDL.
- **Role:** BYPASSRLS, because the jobboard tables have RLS with no policies
  and FORCE on five of them, and the code scopes by caller itself, as it does
  today as superuser. BYPASSRLS reaches only what is granted:
  SELECT/INSERT/UPDATE/DELETE on all tables in `jobboard`, USAGE/SELECT on its
  sequences, `ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA jobboard`
  for future tables, USAGE on `staff` with `SELECT (user_id, permissions) ON
  staff.members`, USAGE on `auth` with `SELECT (id, email) ON auth.users`, and
  USAGE on `wallet` with `SELECT (id, status, activated_at, proposed_by,
  idempotency_key) ON wallet.contract`, which the cancelled-contract sweep reads.
  `connectionLimit: 30`, `KBVE_PG_APPLICATION_NAME=jobboard`, and smaller pools.
- **Verify:** `has_table_privilege` over `jobboard.*`, and `SELECT u.email FROM
  auth.users u WHERE false` as `jobboard`.
- **Cutover:** `kube/jobboard/manifests/jobboard-deployment.yaml:60-74` moves to
  `jobboard-db-url*` keys. Reloader already watches `supabase-shared` (`:12-13`),
  so the ExternalSecret sync restarts it. Note that the kbve namespace also
  carries `supabase-shared` for axum-kbve. Put jobboard's keys in a separate
  target secret, so the reloader annotation can move with it.
- **Risk:** low. Admin review (`membership.rs:225`) is the path to check by
  hand.

### 5. axum-kbve (legacy image): interim role `kbve_legacy`

- **What it does:** the source is not in the repo, and the image cannot be
  rebuilt (`kbve-deployment.yaml:44-46`; `security-audit-2026-11/services.md:26`).
  Its logs show `WalletClient initialized`, `PgCluster initialized` and
  `LotClient initialized source="shared_wallet_pool"`, so it touches wallet,
  jedi PgCluster routes and the `mc` lot tables.
- **Role:** since the code cannot be read, match what it already holds. The pod
  carries the `service_role` JWT, so a DB role with the same reach adds
  nothing an attacker in the pod lacks today. Use `kbve_legacy` BYPASSRLS,
  `GRANT service_role TO kbve_legacy WITH INHERIT TRUE, SET FALSE` (PG 17: its
  privileges without `SET ROLE`), plus the three gaps from step 3
  (`proxy_store_*`, `store.service_*`, the tracker function). Caveat: inherited
  ownership lets it redefine `service_role`-owned objects (the wallet
  functions, the `gh` schema). That still runs as `service_role`, nowhere near
  superuser, but it is wider than the key. `connectionLimit: 40`, pools capped
  by env.
- **Verify:** none is possible ahead of time beyond the grant sweep. After
  cutover, watch the CNPG log for `permission denied` with
  `user_name=kbve_legacy` for a week, add the grants it shows, then remove the
  `service_role` membership in favour of the explicit list. Retire the role
  when axum-kbve is rebuilt from this tree.
- **Cutover:** `kbve-deployment.yaml:214-238` points at `kbve-legacy-db-url*`.
  The image has been copied to `registry.gitlab.com/kbve/workspace/kbve:1.0.296`
  (2026-11-26, `kbve-deployment.yaml:46`), so a rollout no longer depends on the
  node's cache.

### 6. cryptothrone: delete

`cryptothrone-deployment` runs `cryptothrone-web`, built from this tree, which
serves files and sets only `HTTP_PORT`. The `supabase-shared` ExternalSecret,
its ServiceAccount, the valkey-auth RoleBinding and the kilobase reader subject
are deleted with no consumer left. Check after sync: `kubectl get
externalsecret,secret -n cryptothrone` lists no `supabase-shared`.

### 7. arpg: delete

`arpg-web` mounts nothing from `supabase-shared`. The `arpg-server` fleet is
at 0 replicas, its `KBVE_PG_*` env is `optional: true`, and its own comment
says jedi init is non-fatal (`kube/agones/arpg/manifests/fleet.yaml:87-103`).
`DATABASE_URL` (`external-secrets.yaml:59`) is mounted by nothing. Delete the
three URL lines and the `dbpassword` data (`:59-63,77-80`). When the fleet
comes back, it gets an `arpg` role scoped to whatever schema it brings.

### 8. edge functions: delete

`SUPABASE_DB_URL{,_RO}` (`kube/functions/manifests/functions-deployment.yaml:59-68`)
is read by no function. `main` hands workers only `SHARED_ENV` plus a
per-function allowlist, and neither includes a DB URL
(`services/functions/deno/functions/main/index.ts:181-226`). Delete both keys
and `dbpassword` (`functions-externalsecret.yaml:20-21,38-41`). Restart
`kilobase/functions`. Risk: none.

### 9. discordsh: delete

`discordsh-postgres-password` templates `postgres://postgres:<supabase-cluster-app
password>@kilobase-rw…/postgres` (`discordsh-externalsecret.yaml:72-91`). That
database is empty (only `public`, 0 tables; the `discordsh` schema lives in
`supabase`), so the binary cannot be doing useful work with it. Nothing in
`apps/discordsh` reads `KBVE_PG_*`, and no connection was seen. Delete the
ExternalSecret, its store if unused, the env at `deployment.yaml:95-106`, and
`supabase-cluster-app` from `kube/discordsh/manifests/rbac.yaml:21`. Risk: if
the old binary treats a missing `KBVE_PG_RW_URL` as fatal, it crash-loops.
Check the first log lines after the rollout and revert the env if so. When the
in-tree discordsh needs Postgres, it gets a `discordsh` role.

### 10. cube: role `cube`

- **What it does:** a read-only semantic layer. Its PG cubes are `auth.users`
  (`id, role, created_at, last_sign_in_at, email_confirmed_at`) and
  `mc.player`. Pre-aggregations go to cubestore, not Postgres.
- **Role:** `cube` LOGIN BYPASSRLS (`auth.users` has RLS with no policy, and
  `mc.player` has only a `service_role` policy), `ALTER ROLE cube SET
  default_transaction_read_only = on`, USAGE on `auth, mc`, `SELECT (id, role,
  created_at, last_sign_in_at, email_confirmed_at) ON auth.users`, `SELECT ON
  mc.player`. Column grants keep `encrypted_password` and the tokens out even
  if someone adds a cube. `connectionLimit: 10` (maxPool 3 x 3 pods).
- **Cutover:** `cube-values.yaml:51` `user: cube`. In
  `external-secret.yaml:65-68` change the remote key to `cube-db-password`. In
  `kube/kilobase/manifests/cube-external-secrets-rbac.yaml:16`, change
  `resourceNames` to `cube-db-password`. Restart `cube-api` and `cube-worker`.
- **Verify:** as `cube`, run `SELECT id, role FROM auth.users WHERE false` and
  `SELECT player_uuid FROM mc.player WHERE false`. After cutover, the
  `pg_users.count` query in the Cube playground.

### 11-13. herbmail, memes, rentearth: delete

For herbmail and memes, delete the `db-url` template line and the `dbpassword`
data (`herbmail-externalsecret.yaml:40,54-57`, `memes-externalsecret.yaml:40,54-57`).
The pods read only `anon-key` and `service-role-key` (and `memes` reads
nothing else). For rentearth, delete the whole `rentearth-supabase-secrets`
ExternalSecret: `axum-rentearth` reads `axum-rentearth-config` and
`axum-rentearth-secrets` only (`axum-rentearth-deployment.yaml:64-69`). Restart
the pods only to drop the value from memory; no behaviour changes.

### 14. GoTrue: delete the env

Remove `POSTGRES_PASSWORD` (`kube/auth/manifests/supabase-gotrue-auth.yaml:149-153`).
GoTrue's database login is `GOTRUE_DB_DATABASE_URL` from the sealed
`gotrue-database` (`:39-43`). The survey saw no GoTrue connection, so confirm
which user that URL carries before rotating. During a login, run `SELECT
usename FROM pg_stat_activity WHERE client_addr IN (<supabase-auth pod IPs>)`.
Expect `supabase_auth_admin`. If it shows `postgres`, GoTrue becomes a consumer
with its own role (`supabase_auth_admin` already exists, with CREATEROLE).

### 15. PostgREST `authenticator`: its own password

`postgrest-db-uri` builds the `authenticator` URL from the superuser's password
(`kube/external-secrets/manifests/postgrest-external-secret.yaml:37-42`). Rotating
`supabase-postgres` without fixing this breaks the API, and leaking the
authenticator URL leaks the superuser password. Add `authenticator` to
`managed.roles`: `login: true`, `inherit: false`, `inRoles: [anon,
authenticated, service_role]`. List all three, or CNPG reconciles the
memberships away. Give it a generated `authenticator-db-password` and point the
ExternalSecret at that. CNPG sets the new password as soon as the role
reconciles, so PostgREST's new connections fail until `postgrest-db-uri`
refreshes (1m) and Reloader rolls the Deployment. `ows` is reserved in
supautils and already managed, so CNPG reconciling a reserved role is proven.
Verify `kubectl get cluster kilobase -n kilobase -o
jsonpath='{.status.managedRolesStatus}'` lists `authenticator` as reconciled,
then `curl https://api.kbve.com/rest/v1/` → 401/200 as before.

## What replaces the shared Role

`kilobase-secrets-reader-for-discord` (`kube/kilobase/manifests/cross-namespace-rbac.yaml:5-28`)
lets 16 ESO service accounts read 8 secrets. What each actually reads (live
ExternalSecrets):

| Subject (ns) | Reads from kilobase | After this plan |
| --- | --- | --- |
| kbve | supabase-jwt, supabase-postgres, supabase-server-tls, twitch-oauth-config, referral-hash | supabase-jwt, supabase-server-tls, twitch-oauth-config, referral-hash, kbve-wallet-db-password, jobboard-db-password, kbve-legacy-db-password |
| herbmail, memes, irc, arpg, rareicon | supabase-jwt (+ supabase-postgres for herbmail, memes, arpg) | supabase-jwt |
| mail | supabase-jwt (+ its own mail-discord Role) | unchanged |
| rows, rows-chuckrpg-beta | supabase-jwt, ows-db-password | supabase-jwt, ows-db-password |
| stalwart | stalwart-db-password | stalwart-db-password |
| cryptothrone | supabase-jwt, supabase-postgres | nothing (ExternalSecret deleted) |
| rentearth | supabase-jwt, supabase-postgres | nothing (ExternalSecret deleted) |
| firecracker | supabase-postgres | nothing (deleted) |
| rows-rentearth-release, herbmail-game | — (namespaces do not exist) | drop |

`supabase-db` has no reader at all. Drop it.

Replacement, in `cross-namespace-rbac.yaml`, following the file's own
`mail-discord-db-password-reader` precedent (`:104-135`):

- **One Role per secret, each naming one `resourceName`**, bound only to the
  consumers of that secret: `ows-db-password-reader` (rows, rows-chuckrpg-beta),
  `stalwart-db-password-reader`, `kbve-wallet-db-password-reader`,
  `jobboard-db-password-reader`, `kbve-legacy-db-password-reader` and
  `windmill-db-password-reader` (replacing
  `supabase-postgres` in `kube/windmill/manifests/rbac.yaml:12`). Plus
  `kbve-misc-reader` for kbve's `supabase-server-tls`, `twitch-oauth-config`
  and `referral-hash`, which no one else reads.
- `supabase-jwt-reader` (one resourceName) bound to kbve, herbmail, memes,
  irc, mail, rows, rows-chuckrpg-beta, arpg and rareicon. It stays
  shared until tier 1 #5 takes the signing secret out of verifiers. Then it
  shrinks to the few that need `anon-key`.
- Delete `kilobase-secrets-reader-for-discord` and `notification-bot-read-secrets`
  last, after every ExternalSecret has synced against the new Roles. An
  ExternalSecret whose read is denied keeps the last synced Secret but goes
  `SecretSyncedError`. Check `kubectl get es -A | grep -v True` before
  deleting.

Also outside that file:
- `kube/clickhouse/manifests/external-secrets-rbac.yaml:9-16` is a
  **ClusterRole**, so clickhouse's ESO can read `supabase-postgres`,
  `supabase-cluster-app` and `supabase-superuser` in every namespace. It uses
  only `supabase-superuser` (`postgres-externalsecret.yaml:36-42`). Delete the
  ClusterRole and its binding, and cut the kilobase Role (`:31-42`) to
  `supabase-superuser`.
- `kube/forgejo/manifests/rbac.yaml` no longer lists `supabase-postgres`, which
  nothing in the forgejo namespace reads.
- `kube/discordsh/manifests/rbac.yaml:21`: drop `supabase-cluster-app` (step 9).

## Ordered checklist

One consumer per commit. Each commit lands, syncs and passes its check before
the next one starts.

1. [ ] **firecracker**: delete the ExternalSecret, store, SA and env, and drop
   the subject from the shared binding. Check: `kubectl -n firecracker get
   secret supabase-shared` is gone, and the pod logs `billing OFF`.
2. [ ] **functions, herbmail, memes, rentearth, arpg**: delete the unused URL
   keys and rentearth's ExternalSecret. Check: `kubectl get es -A` all True,
   pods healthy.
3. [ ] **GoTrue**: `POSTGRES_PASSWORD` is removed (!810). Still to do: record
   which user `gotrue-database` logs in as.
4. [ ] **discordsh**: remove the URL env and ExternalSecret. Watch first-boot
   logs.
5. [ ] **windmill**:
   1. `windmill-db-password` generator and `managed.roles` entry (`inRoles:
      windmill_admin, windmill_user`), done;
   2. migration `20261221231046`: ownership transfer and default privileges for
      `windmill`, applied 2026-12-23;
   3. read-only pre-check as `windmill`, clean 2026-12-23;
   4. ExternalSecret and RBAC swap, written. Merging it restarts app and
      workers through Reloader;
   5. check: zero `postgres` backends in `pg_stat_activity`, jobs run, and a
      flow that creates a workspace object succeeds.
6. [x] **Game servers**: cryptothrone's ExternalSecret deleted (#131), arpg
   already gone in step 2. Check: cryptothrone.com serves, and no
   `supabase-shared` Secret is left in the namespace.
7. [ ] **kbve-wallet**: migration, role and secret, swap `kbve-wallet-deployment`.
   Check: balance, store catalog, Stripe test topup, referral redirect.
8. [ ] **jobboard**: same pattern. Check: profile edit and admin review queue.
9. [ ] **cube**: role, user and secret. Check: a `pg_users` query.
10. [ ] **axum-kbve**: `kbve_legacy` interim role, then remove `db-url*` from
    `kube/kbve/manifests/kbve-externalsecret.yaml:40-42` and `supabase-postgres`
    from its data (`:59-62`). Watch the CNPG log for a week, then narrow.
    `kbve-mc` (`kube/kbve/manifests/kbve-mc-deployment.yaml`) also logs in with
    `db-url*` and needs its own role before those keys go.
11. [x] **authenticator**: own password via `managed.roles`, PostgREST rollout
    (!879).
12. [ ] **RBAC**: the per-secret Roles, the `supabase-jwt-reader` Role, delete
    the shared Role and binding, fix the clickhouse ClusterRole and the forgejo
    and discordsh Roles.
13. [ ] **Prove it:** `SELECT usename, client_addr, count(*) FROM
    pg_stat_activity WHERE usename IN ('postgres','supabase_admin') GROUP BY
    1,2` shows only kilobase-internal callers (dbmate jobs, realtime,
    storage-api, pg_durable). `kubectl auth can-i get secret/supabase-postgres
    -n kilobase --as=system:serviceaccount:<ns>:<sa>` returns `no` for every
    former subject.
14. [ ] **Rotate `supabase-postgres`** (re-seal `sealed-postgres-db-login.yaml`).
    CNPG sets the new password, and `dbmate-creds` follows on its next refresh.
    After this, any copy of the old URL that leaked is dead.
15. [ ] The CiliumNetworkPolicy on the CNPG and pooler pods (audit #1's second
    half, `security-audit-2026-11/lateral.md` fix 4), with its allowlist built
    from the consumers above. Firecracker, functions and rentearth are no
    longer on it.

## Where the `supabase-postgres` password is still needed

After step 14, the rotation scope is these, all inside `kilobase`:

| Holder | Where | Why |
| --- | --- | --- |
| CNPG superuser | `kube/kilobase/manifests/postgres-cluster.yaml:38-39` (source `sealed-postgres-db-login.yaml`) | `superuserSecret`; CNPG sets the `postgres` password from it |
| dbmate | `kube/kilobase/manifests/dbmate-runner-secret.yaml:90-94` → `dbmate-creds` → `kube/kilobase/templates/dbmate-runner-job.yaml:102-106` | migrations create roles, transfer ownership, and grant across schemas owned by `supabase_admin`/`supabase_auth_admin` |
| Restore drill | `kube/kilobase/manifests/backup-restore-test.yaml:122` | the throwaway cluster's superuser; uses the same secret by design |
| CNPG's own `kubectl cnpg psql` / operator | in-cluster | operational access |

Nothing outside `kilobase` should be able to read it, and step 13 checks that.

Adjacent, not in this plan's scope, but rotate-worthy for the same reason:
`supabase_admin` (superuser, `supabase-superuser`) is held by `storage-api`
(`kube/storage-api/manifests/storage-api-external-secret.yaml:17`), realtime
(`kube/realtime/manifests/realtime-statefulset.yaml:59-61`) and ClickHouse's
`supabase_postgres` named collection
(`kube/clickhouse/manifests/clickhouse-installation.yaml:23-33`, nothing in the
repo queries it). Storage should move to `supabase_storage_admin` as upstream
does. Realtime needs `supabase_realtime_admin` with replication. ClickHouse's
collection can probably be deleted.

## Open questions

- Which user is inside the sealed `gotrue-database` URL (step 3 answers it).
- What axum-kbve actually queries. The interim role and
  the permission-denied log answer it without its source.
- Whether an upgrade's new Windmill migrations need more than schema ownership.
  Grep them before each chart bump (section 2).

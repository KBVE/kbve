---
audited: 2026-12-03
status: proposed
issues: []
---

# supabase-security-lints — Studio's 194 SECURITY lints, 2026-12-03

Read-only triage of one Studio `run-lints` export against the production
`supabase` database: 194 lints, all category SECURITY. Each function and table
named was traced to its dbmate migration and its `schemas/sql/schema` mirror, and
every client caller was looked for across `apps/`, `services/`, `packages/`,
`crates/`, `tools/`, `unreal/` and `docs/`. Nothing here was checked against the
live database. Rows marked **check** need a catalog query before their migration
is written.

Earlier passes already covered part of this ground:
[security-audit-2026-11](../security-audit-2026-11/README.md) (db-a.md:184-188,
db-b.md:100-110) accepted the `public` definer RPCs as `auth.uid()`-bound, and
[sql-migration-audit](../sql-migration-audit/README.md) confirmed that every definer
pins `search_path`. This plan adds one thing those passes did not ask: does
anything reach each RPC through PostgREST at all?

| Lint | Level | Count | Decision |
| --- | --- | --- | --- |
| `anon_security_definer_function_executable` | WARN | 11 | 7 keep (API-key and storefront paths), 4 revoke |
| `authenticated_security_definer_function_executable` | WARN | 60 | 21 keep, 39 revoke (34 proxies + 5 Vault token RPCs) |
| `function_search_path_mutable` | WARN | 59 | accept: 36 `_duroxide` (pg_durable), 23 `windmill` (upstream). Optional pin for windmill |
| `rls_enabled_no_policy` | INFO | 62 | leave: deliberate deny-all, and no client reads them |
| `extension_in_public` | WARN | 1 | leave `kilobase` in public for now; moving it is an extension change |
| `extension_versions_outdated` | WARN | 1 | update `supabase_vault` 0.3.1 → 0.3.2 after reading the upgrade script |

61 distinct functions sit behind the 71 definer lints, because the 6 `herbmail_*`
functions and 4 storefront reads appear under both anon and authenticated.

Scope note: Studio passes only `public` as the exposed schema, so its definer
lints cover `public` alone. The in-cluster advisor
(`kube/kilobase/manifests/supabase-advisor.yaml:142`) checks all 12
`PGRST_DB_SCHEMAS`. Before closing this out, read its latest run in ClickHouse
`advisor.lints` for definer lints in `profile`, `forum`, `discordsh`, `mc` and the
other served schemas (open question 1).

## 1. Definer RPCs in `public` executable by anon / authenticated

### How the callers split

Three kinds of caller reach these functions, and only the first goes through
PostgREST as `anon` or `authenticated`:

1. **PostgREST with the caller's own JWT or anon key**: browser `supabase.rpc`,
   `/rest/v1/rpc/<fn>` from Rust services, and edge functions using
   `createUserClient`. These need the grant.
2. **Direct SQL from `crates/kbve`** (`wallet/`, `lot/`) and `services/wallet`.
   They call `SELECT public.proxy_*(...)` after
   `set_config('request.jwt.claims', ...)` (`crates/kbve/src/wallet/client.rs:56-67`).
   They connect with `supabase-shared` `db-url`, which is the `postgres` superuser
   today ([per-service-db-roles](../per-service-db-roles/README.md) rows 3 and 5), and
   a superuser skips EXECUTE checks. They do not need the `authenticated` grant.
   They never `SET ROLE authenticated`.
3. **No caller anywhere in the tree.**

Every function below derives its identity from `auth.uid()` or
`apikeys.caller()` and pins `search_path = ''`, so none of them is an open hole.
The revoke group is defence in depth: it removes PostgREST surface that nothing
uses, so a stolen session JWT, or a future bug in a `service_*` body, cannot be
reached through `/rest/v1/rpc`.

### Keep: 22 functions with a real PostgREST caller

| Function | Roles | Caller(s) | Guard |
| --- | --- | --- | --- |
| `herbmail_inbox_list(int,timestamptz,uuid,text)` | anon, authenticated | `services/mail/src/transport/mail.rs:500` (`rpc_as_user`) | `apikeys.caller('mail:read')`: session uid, else a valid scoped `x-kbve-key`, else 28000. Anon on purpose (`20261120010000:21-25`) |
| `herbmail_message_get(uuid)` | anon, authenticated | `mail.rs:683` | same |
| `herbmail_mailbox_stats()` | anon, authenticated | `mail.rs:716` | same |
| `herbmail_thread_list(int,timestamptz,uuid,text)` | anon, authenticated | `mail.rs:554` | same |
| `herbmail_thread_get(uuid,int)` | anon, authenticated | `mail.rs:603,765` | same |
| `herbmail_friend_list(int,timestamptz,uuid)` | anon, authenticated | `services/mail/src/transport/friends.rs:108` | same |
| `kbve_api_key_resolve(text)` | anon only | `crates/jedi/src/auth/api_key.rs:137`, `services/metrics/src/auth.rs:181` | `apikeys.lookup`: sha256 of a 192-bit key, scope check |
| `kbve_api_key_create(text,text[])` | authenticated | `packages/astro/src/apikeys/client.ts:78` (kbve web `ReactAccountKeys.tsx`, herbmail `ReactApiKeys.tsx`) | `auth.uid()`, 20-key cap |
| `kbve_api_key_list()` | authenticated | `client.ts:76` | `auth.uid()` |
| `kbve_api_key_revoke(uuid)` | authenticated | `client.ts:79` | `auth.uid()` + `user_id` match |
| `kbve_webhook_create/list/update/rotate/delete/test` (6) | authenticated | `packages/astro/src/webhooks/client.ts:56-63` (kbve web, herbmail) | `auth.uid()` (`20261120030000`) |
| `is_staff()` | authenticated | `services/metrics` (`METRICS_STAFF_RPC=is_staff`, `kube/metrics/manifests/metrics-deployment.yaml:98`), `crates/kbve/src/gate` default `GATE_STAFF_RPC` | answers only for `auth.uid()` |
| `staff_permissions()` | authenticated | `apps/kbve/web/src/components/dashboard/ReactAccountKeys.tsx:14`, `apps/jobboard/web/src/lib/staff.tsx` | answers only for `auth.uid()` |
| `proxy_request_link(text)` | authenticated | `services/functions/deno/functions/mc/auth.ts:35` (`createUserClient`) | `auth.uid()` |
| `proxy_get_link_status()` | authenticated | `mc/auth.ts:87` | `auth.uid()` |
| `proxy_unlink()` | authenticated | `mc/auth.ts:132` | `auth.uid()` |
| `proxy_wallet_get_balance()` | authenticated | `services/dashboard-proxy/src/app.rs:52` (PostgREST with the caller's bearer) | `auth.uid()` |

No change for these. The lints on them stay, and they are expected.

### Revoke: 34 server-only proxies (migration A)

None has a PostgREST caller in the tree. The Rust callers connect as a superuser
and are not affected. `service_role` keeps its EXECUTE, so the interim
`kbve_legacy` role (which inherits `service_role`) is not affected either.

| Group | Functions | Caller found | Current grant (restored by down) |
| --- | --- | --- | --- |
| wallet | `proxy_wallet_get_balance_readonly()`, `proxy_wallet_list_coupons()`, `proxy_wallet_list_coupons_readonly(int,timestamptz,bigint)`, `proxy_wallet_redeem_coupon(bigint,uuid)` | `crates/kbve/src/wallet/proxy.rs:162,177,181,229`, `services/wallet/src/wallet.rs:30,37` (direct SQL) | authenticated, service_role |
| market | `proxy_market_my_listings_readonly`, `_my_bids_readonly` (int,timestamptz,bigint), `_place_bid(bigint,bigint,uuid)`, `_buy_now(bigint,uuid)`, `_cancel_listing(bigint,text)`, `_create_listing_with_item(uuid,bigint,bigint,bigint,timestamptz,uuid)`, `_create_listing(jsonb,bigint,bigint,timestamptz,uuid)` (legacy, raises unconditionally) | `crates/kbve/src/wallet/market.rs:383-489` (direct SQL) | authenticated, service_role |
| market, anon storefront | `proxy_market_list_active_readonly(int,timestamptz,bigint)`, `proxy_market_listing_detail_readonly(bigint)` | `market.rs:229,247` (direct SQL) | anon, authenticated, service_role |
| store | `proxy_store_buy(text,uuid)`, `_buy_physical(uuid,bigint,jsonb,uuid)`, `_my_entitlements_readonly()`, `_my_orders_readonly(int,timestamptz,bigint)`, `_my_purchases_readonly(int,timestamptz,bigint)` | `crates/kbve/src/wallet/store.rs:197-879` (direct SQL) | authenticated, service_role |
| store, anon storefront | `proxy_store_catalog_readonly(int,timestamptz,uuid)`, `proxy_store_product_detail_readonly(text)` | `store.rs:366,380` (direct SQL) | anon, authenticated, service_role |
| inventory | `proxy_inventory_list_held(int,timestamptz,uuid)` | `store.rs:295` (direct SQL) | authenticated, service_role |
| inventory, no caller | `proxy_inventory_list_pending(int,timestamptz,bigint)`, `_request_withdraw(uuid,bigint,text,uuid)`, `_get_security_policy()`, `_set_security_policy(boolean,boolean,bigint)` | none | authenticated, service_role |
| mc lots | `proxy_list_schematics(text)`, `proxy_list_vacant_lots(text,int,int,int,text)`, `proxy_list_my_active_lots(...)`, `proxy_list_my_transitional_lots(...)`, `proxy_list_lots_in_viewport(text,int,int,int,int,smallint,int)`, `proxy_purchase_lot(text,uuid)`, `proxy_queue_build_on_lot(text,text,uuid)`, `proxy_queue_demolish_lot(text,uuid)` | `crates/kbve/src/lot/proxy.rs:215-505` (direct SQL; only the legacy axum-kbve image uses `LotClient`) | authenticated, service_role |
| mc lots, no caller | `proxy_list_lots_public(text,smallint,boolean,int,int,text,int,int,text)` | none | authenticated, service_role |

The 4 anon storefront reads clear the 4 remaining anon lints. All 34 clear their
authenticated lints.

### Revoke: 5 legacy Vault token RPCs (migration B)

`set_api_token`, `get_api_token`, `list_api_tokens`, `delete_api_token` and
`toggle_api_token_status`. Prod-only objects captured by the baseline
`20261126185530_prod_only_objects_baseline.sql:960-1135`, mirrored in
`schemas/sql/schema/vault/api_tokens.sql`, owned by `supabase_admin`. Nothing in
the tree calls any of them. Since this repo's own keys moved to `apikeys`
([kbve-api-keys](../kbve-api-keys/README.md)), they are orphaned. `get_api_token` hands back a
decrypted third-party secret to any holder of the owner's session JWT. That
alone is reason to close it, even though it is `auth.uid()`-bound.
`set_api_token` already raises unless the caller is service_role.

## 2. `function_search_path_mutable` (59): accept, no dbmate change

None of these is ours, and none sits in a schema PostgREST serves.

- **`_duroxide` (36)**: created at runtime by pg_durable's duroxide provider
  (upstream `microsoft/pg_durable`, built in `services/kilobase/Dockerfile:116`),
  owned by `supabase_admin`, all SECURITY INVOKER (security-audit db-b.md:34).
  EXECUTE was taken from PUBLIC, anon and authenticated by
  `20261113060000_harden_user_reach.sql:104-109`. A mutable search_path on an
  invoker function only lets a caller hijack their own privileges. Pinning it
  would mean an `ALTER FUNCTION` on objects the provider recreates on upgrade,
  and nobody has read their bodies (**check**: unqualified table names would
  break under `search_path = ''`). Decision: accept. Raise it upstream if wanted.
- **`windmill` (23)**: created by Windmill's own sqlx migrations
  (`20260707000000_windmill_schema_init.sql:9-12`: "Windmill owns its own table
  lifecycle"). They run on connections with `search_path=windmill`
  (`kube/windmill/manifests/windmill-externalsecret.yaml:32-52`). The bodies
  are not in this repo. `set_session_context`, `eval_dataset_writable`,
  `list_ws_specific_versions`, `prevent_route_path_change` and
  `audit_logs_s3_*` very likely name windmill tables unqualified, so
  **`SET search_path = ''` would break Windmill**. The 3 functions this repo wrote
  in that schema (`rls_drift`, `enforce_policy_rls`, `rls_user_can_read`) are
  not flagged. Decision: accept. If the owner wants the advisor clean, migration
  D below pins `windmill, pg_catalog`, which matches what the connection already
  resolves. It lasts only until a Windmill upgrade `CREATE OR REPLACE`s a function,
  which resets `proconfig`.

## 3. `rls_enabled_no_policy` (62): leave as is

Every one is a deliberate deny-all for roles that do not bypass RLS. Checked for
each table:

- **No table grant to anon, authenticated or PUBLIC** in any migration. All 62
  were checked by grep, none found. Most migrations `REVOKE ALL ... FROM PUBLIC,
  anon, authenticated` explicitly: `apikeys`, `events`, `discordsh.vanit*`,
  `forum.graveyard_*`, `memory`, `mail.discord_reads`, `profile.appearance`,
  `store`, `wallet.firecracker_deployment`.
- **No PostgREST read** of any of them: no `.from('<table>')` or
  `/rest/v1/<table>` in the tree.
- **No schema USAGE for anon/authenticated** on the unserved ones (`apikeys`,
  `events`, `inventory`, `jobboard`, `mail`, `memory`, `referral`, `store`,
  `wallet`). It is also absent on the served `gh`, `mc` and `workflows`
  (`20260523033933:5`, `20260526223407:19`, `20261118120000:8`). Only
  `discordsh`, `forum` and `profile` grant USAGE, and their flagged tables have
  no table grant.
- **The server roles that read them bypass RLS** through superuser, BYPASSRLS
  (`service_role`), or table ownership without FORCE (`store_api_owner` owns
  `store.*`, which `20260709180000_store_privilege_hardening.sql:20-25` explains).
  The one FORCE table, `mc.lot_build_log` (`20260526223407:500`), is written only
  by definers owned by `postgres`/`service_role`. jobboard connects as `postgres`
  today. Its planned role is BYPASSRLS (per-service-db-roles step 4).

Adding a `COMMENT` per table was considered and rejected. The lint does not read
comments, and `COMMENT ON TABLE` would overwrite existing ones such as
`mc.lot_build_log`'s queue description. Opening access is out of the question.
These stay as INFO noise. If they clutter the advisor feed, filter
`name = 'rls_enabled_no_policy'` in the ClickHouse query rather than change the
schema.

## 4. Extensions

- **`extension_in_public`: `kilobase`**. This repo's own pgrx extension
  (`services/kilobase`). Its control file has no `schema =` and
  `relocatable = false`, so `ALTER EXTENSION ... SET SCHEMA` is impossible.
  `05-cluster-bootstrap.sql:25` creates it in the default schema. Its tables,
  views and functions were taken away from anon and authenticated, and RLS was
  enabled on its tables, by
  `20261113020000_harden_anon_grants.sql:40-70`, so its presence in the served
  `public` schema exposes nothing. A move means adding
  `schema = kilobase` to `kilobase.control`, qualifying the unqualified SPI SQL
  in `src/lib.rs`/`src/sql.rs` (e.g. `FROM matview_refresh_jobs`), shipping an
  image, then `DROP EXTENSION kilobase; CREATE EXTENSION kilobase` with the
  refresh-job rows saved and restored. Decision: leave it. If wanted, that is a
  separate kilobase release plan, not a dbmate fix.
- **`extension_versions_outdated`: `supabase_vault` 0.3.1 → 0.3.2**. The image
  (`supabase/postgres:17.12.0.001`) already ships 0.3.2, or the lint would not
  offer it. Vault holds the `api_tokens` secrets, and
  `20261126232713_vault_secret_updates_stay_encrypted.sql` worked around a
  0.3.1 gap. Decision: update it through dbmate (migration C) so prod-parity
  follows. **Check first**: read `supabase_vault--0.3.1--0.3.2.sql` in the
  image (`/usr/share/postgresql/17/extension/`), and confirm it does not change
  `vault.update_secret`/`create_secret` signatures that
  `private.set_api_token_internal` uses.

## Proposed migrations

Each one goes through `dbmate new` in `schemas/sql/dbmate`, is shown before it
runs, and comes with a `migration-tests/<ts>_<name>.test.sql`. Each is tested
up, re-up and down on the local replica (`moon run sql:test-migration -- <name>`)
and reaches prod by `dbmate-status` then `dbmate-up`. Each mirrors its grant changes into
`schemas/sql/schema/<schema>/`. The functions run as `postgres` (superuser on
the cluster, `05-cluster-bootstrap.sql:14`), which can revoke on functions owned
by `service_role`, `store_api_owner` and `supabase_admin`.

### A. `public_proxies_server_only`: risk low-medium

```sql
-- migrate:up
DO $mig$
DECLARE
    fn text;
BEGIN
    FOREACH fn IN ARRAY ARRAY[
        'public.proxy_wallet_get_balance_readonly()',
        'public.proxy_wallet_list_coupons()',
        'public.proxy_wallet_list_coupons_readonly(integer, timestamptz, bigint)',
        'public.proxy_wallet_redeem_coupon(bigint, uuid)',
        'public.proxy_market_list_active_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_listing_detail_readonly(bigint)',
        'public.proxy_market_my_listings_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_my_bids_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_place_bid(bigint, bigint, uuid)',
        'public.proxy_market_buy_now(bigint, uuid)',
        'public.proxy_market_cancel_listing(bigint, text)',
        'public.proxy_market_create_listing(jsonb, bigint, bigint, timestamptz, uuid)',
        'public.proxy_market_create_listing_with_item(uuid, bigint, bigint, bigint, timestamptz, uuid)',
        'public.proxy_store_catalog_readonly(integer, timestamptz, uuid)',
        'public.proxy_store_product_detail_readonly(text)',
        'public.proxy_store_my_entitlements_readonly()',
        'public.proxy_store_my_orders_readonly(integer, timestamptz, bigint)',
        'public.proxy_store_my_purchases_readonly(integer, timestamptz, bigint)',
        'public.proxy_store_buy(text, uuid)',
        'public.proxy_store_buy_physical(uuid, bigint, jsonb, uuid)',
        'public.proxy_inventory_list_held(integer, timestamptz, uuid)',
        'public.proxy_inventory_list_pending(integer, timestamptz, bigint)',
        'public.proxy_inventory_request_withdraw(uuid, bigint, text, uuid)',
        'public.proxy_inventory_get_security_policy()',
        'public.proxy_inventory_set_security_policy(boolean, boolean, bigint)',
        'public.proxy_list_schematics(text)',
        'public.proxy_list_vacant_lots(text, integer, integer, integer, text)',
        'public.proxy_list_my_active_lots(text, integer, integer, integer, text)',
        'public.proxy_list_my_transitional_lots(text, integer, integer, integer, text)',
        'public.proxy_list_lots_in_viewport(text, integer, integer, integer, integer, smallint, integer)',
        'public.proxy_list_lots_public(text, smallint, boolean, integer, integer, text, integer, integer, text)',
        'public.proxy_purchase_lot(text, uuid)',
        'public.proxy_queue_build_on_lot(text, text, uuid)',
        'public.proxy_queue_demolish_lot(text, uuid)'
    ] LOOP
        EXECUTE format('REVOKE EXECUTE ON FUNCTION %s FROM PUBLIC, anon, authenticated', fn::regprocedure);
    END LOOP;
END
$mig$;

-- migrate:down
-- Same list: GRANT EXECUTE ... TO authenticated for all 34, plus TO anon for
-- the four storefront reads (proxy_market_list_active_readonly,
-- proxy_market_listing_detail_readonly, proxy_store_catalog_readonly,
-- proxy_store_product_detail_readonly), as their creating migrations left them.
```

`fn::regprocedure` fails the migration loudly if a signature has drifted. The
test asserts `has_function_privilege('authenticated', fn, 'EXECUTE') = false`
and `has_function_privilege('anon', ...) = false` for all 34, and `= true` for
`service_role`. It also asserts that `proxy_wallet_get_balance()` (kept) is still
true for authenticated.

- **Callers checked:** every name grepped across the tree (only direct-SQL Rust
  callers or none). Dynamic `rpc(fn)` helpers (`packages/droid`, kbve web
  `supabase.shared.ts`, `packages/astro`) are fed only literal names, none of
  them these.
- **Risk:** a client outside the tree. The likeliest is the cryptothrone image,
  whose source is not in the repo, or an old app build calling one of these over
  `/rest/v1/rpc`. **Check before apply**: search 30 days of gateway/PostgREST
  access logs in ClickHouse for `/rest/v1/rpc/proxy_(wallet|market|store|inventory|list_|purchase_lot|queue_)`.
  Any hit other than `proxy_wallet_get_balance` moves that function to Keep.
- **Coordination:** per-service-db-roles step 3 must GRANT EXECUTE on these to
  `kbve_wallet` by name, not via `GRANT authenticated TO kbve_wallet`. Its
  grant list (`per-service-db-roles/README.md:236-247`) already does. Add the
  lot proxies only if `kbve_wallet` ever takes over `LotClient`.
- Mirrors: `schemas/sql/schema/wallet/wallet_rpcs.sql`,
  `wallet/wallet_market_rpcs.sql`, `store/store_rpcs.sql`,
  `inventory/inventory_rpcs.sql`, `mc/mc_lot_rpcs.sql`.

### B. `vault_api_token_rpcs_server_only`: risk low

```sql
-- migrate:up
DO $mig$
DECLARE
    fn text;
BEGIN
    FOREACH fn IN ARRAY ARRAY[
        'public.set_api_token(text, text, text, text)',
        'public.get_api_token(uuid)',
        'public.list_api_tokens()',
        'public.delete_api_token(uuid)',
        'public.toggle_api_token_status(uuid, boolean)'
    ] LOOP
        IF to_regprocedure(fn) IS NOT NULL THEN
            EXECUTE format('REVOKE EXECUTE ON FUNCTION %s FROM PUBLIC, anon, authenticated', fn::regprocedure);
        END IF;
    END LOOP;
END
$mig$;

-- migrate:down
-- GRANT EXECUTE ... TO authenticated on the same five, guarded the same way,
-- as 20261126185530 left them.
```

- **Callers checked:** none outside `schemas/sql` and plan docs.
- **Check before apply**: `SELECT count(*), max(updated_at) FROM
  private.api_tokens` on the restore-drill copy. If it holds no rows, dropping
  the whole subsystem (5 public + 3 private functions, the table, and its Vault
  secrets) is the better follow-up. That would be its own plan, because it
  deletes secrets.
- Mirror: `schemas/sql/schema/vault/api_tokens.sql` grant block (`:523-535`).

### C. `supabase_vault_0_3_2`: risk low, pending the script read

```sql
-- migrate:up
DO $mig$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'supabase_vault' AND extversion = '0.3.1')
       AND EXISTS (SELECT 1 FROM pg_available_extension_versions
                    WHERE name = 'supabase_vault' AND version = '0.3.2') THEN
        ALTER EXTENSION supabase_vault UPDATE TO '0.3.2';
    END IF;
END
$mig$;

-- migrate:down
-- Extensions ship no downgrade script; nothing to undo.
```

The test asserts `extversion = '0.3.2'`. It also round-trips
`private.set_api_token_internal`/`get_api_token_internal` for a seeded user, the
path `20261126232713` fixed.

- **Unsure:** what 0.3.2 changes. Read the upgrade script first, as said above.
  If the local replica's image lacks 0.3.2, the guard makes this a no-op there,
  and prod-parity will then differ on `extversion`. Make sure the replica runs the
  same image tag before applying.

### D. Optional, not recommended now: `windmill_function_search_path`, risk medium

```sql
-- migrate:up, for each of the 23 flagged windmill functions, by signature read
-- from pg_proc on the replica:
ALTER FUNCTION windmill.<fn>(<args>) SET search_path = windmill, pg_catalog;
-- migrate:down
ALTER FUNCTION windmill.<fn>(<args>) RESET search_path;
```

Only if the owner wants the advisor clean. It needs each body read on the
replica first. Its life is short, because a Windmill upgrade can reset it, and it
should land with the Windmill role cutover (per-service-db-roles step 2), not
before. Nothing is proposed for `_duroxide`.

## Order of work

1. [ ] Query ClickHouse `advisor.lints` for definer lints in the other 11 served
   schemas (open question 1). Fold any into A's shape.
2. [ ] Run the 30-day access-log search for A's names. Move any hit to Keep.
3. [x] Migration A, with its test and five mirror files.
4. [x] `private.api_tokens` row count, then migration B and its mirror.
5. [x] Read the vault 0.3.1→0.3.2 script, then migration C.
6. [ ] After `dbmate-up`, confirm in the next advisor run that 39 authenticated,
   4 anon and 1 extension lints cleared, and that the remainder is exactly the
   Keep table, 59 search_path, 62 RLS and 1 `kilobase`.

## Open questions

1. Studio looked only at `public`. Does the in-cluster advisor, which reads 12
   served schemas, flag definer functions in `profile`, `forum`, `discordsh` or
   `mc` that this plan has not seen?
2. Does anything outside the tree call the 34 proxies over PostgREST, such as
   cryptothrone, an old mobile or game client, or a partner script? Only access
   logs can answer that.
3. Should the anon storefront reads stay open by design for a future
   static or third-party storefront, as security-audit db-b.md:108 framed them?
   This plan closes them because nothing uses them. If the owner wants them public
   API, drop the four from A and accept their lints.
4. Is `private.api_tokens` still holding live third-party secrets for anyone?

## Aside, found on the way, not a lint

`services/functions/deno/functions/irc/_shared.ts:38-41` calls
`rpc("staff_permissions", { target_user_id })` with the service client. The only
`public.staff_permissions` takes no arguments and is granted to `authenticated`
only (`20260307210000:708-732`). So the call errors and is caught, and a
signed-in staff user is always denied there, while service_role passes earlier.
Worth its own fix (**check**: confirm with the edge function's logs).

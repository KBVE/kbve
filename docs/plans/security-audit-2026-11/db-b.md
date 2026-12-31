# Supabase DB audit, part B

Scope: profile, rentearth, mc, gh, authz, tracker, storage, graphql_public / pg_graphql, plus the
schemas PostgREST does not serve (wallet, inventory, store, staff, mail, private, referral, net,
supabase_functions, _duroxide, ...) and every definer function or view in a served schema that reaches
into them. Read-only: catalog queries on supabase-cluster-2 (a replica, `pg_is_in_recovery()=f` at
query time; no writes, no SET ROLE), plus anon `GET ?limit=1` probes that recorded only the status
code and whether any rows came back. Date: 2026-11-12.

PostgREST serves (kube/postgrest/manifests/postgrest-deployment.yaml): `public, storage,
graphql_public, tracker, profile, rentearth, meme, discordsh, forum, mc, gh, authz`.

## Headline

Nothing in scope lets anon or a normal user read another user's wallet, inventory, store or mc
data, or move KHash or credits for anyone but themselves. Every wallet, inventory, store and mc
mutation that PostgREST can reach is a `public.proxy_*` SECURITY DEFINER function with
`search_path=''`. Each one resolves the caller with `auth.uid()` (directly or through
`inventory.caller_account` / `private.proxy_*_caller_account` / `wallet.proxy_ensure_user_account`).
None of them accepts a user or account id. The `service_*` functions behind them check ownership,
self-trade, status, expiry, qty and price bounds, and hold row locks.

The findings are one privacy oracle (Medium) and several defence-in-depth gaps (Low). None of the
Low items is reachable through PostgREST today.

## Findings

| # | Sev | Object | Who can do what | Evidence | Migration |
|---|-----|--------|-----------------|----------|-----------|
| 1 | Medium | `profile.is_blocked_by(p_blocked_id uuid, p_blocker_id uuid)`, SECURITY DEFINER | Any authenticated user can call `POST /rpc/is_blocked_by` with `Content-Profile: profile` and get a true/false answer to "did user A block user B" for **any** pair of uuids. That includes "did X block me", which `service_friend_request` deliberately hides ("Any other answer tells them they were blocked"). `profile.user_id_for_username` (also authenticated-executable) turns a username into a uuid, so the oracle works from usernames alone. | `has_function_privilege('authenticated', …)=t`; profile is in PGRST_DB_SCHEMAS and authenticated has USAGE on it. The migration comment says "authenticated never calls this directly", but PostgREST exposes every function in a served schema. | 20260913070000_profile_friendships.sql (grant at lines 123-126); user_id_for_username: 20260913080000_mail_send_to_friends.sql:144-145 |
| 2 | Low | `forum.is_staff(p_user_id uuid)`, SECURITY DEFINER | Authenticated users can test whether any uuid belongs to staff (`staff.members.permissions <> 0`). This is a staff-membership oracle that reaches into the unexposed `staff` schema. `public.is_staff()` answers only for `auth.uid()` and is fine. | authenticated EXECUTE=t; the body reads `staff.members` by parameter | 20260429210000_forum_staff_comment_rpcs.sql:52-53 |
| 3 | Low | `net.http_get/http_post/http_delete/worker_restart/wake`, plus tables `net.http_request_queue` and `net._http_response` | anon and authenticated have USAGE on `net` and EXECUTE on all of its functions. PUBLIC has full DML and TRUNCATE on the queue and response tables, with RLS off. A session running as either role could make outbound HTTP requests from the DB (SSRF), read other requests' responses, or restart the worker. **Not reachable today:** `net` is not served, and no definer or invoker function in a served schema references `net.`. | catalog grants; no references found | Extension default (pg_net 0.20.4); no dbmate migration |
| 4 | Low | `supabase_functions.hooks` and `supabase_functions.migrations` | anon and authenticated have every privilege, TRUNCATE included, with RLS off. Default privileges in `supabase_functions` grant the same on future tables. Not served by PostgREST. Both tables hold 0 rows. | role_table_grants; pg_default_acl | Supabase image default |
| 5 | Low | `_duroxide` schema (pg_durable) | anon and authenticated have USAGE plus EXECUTE on every function, including `cleanup_schema`, `delete_instances_atomic`, `enqueue_*` and `prune_executions`. All of them are SECURITY INVOKER. Only `_worker_ready` has a table grant (PUBLIC SELECT, RLS off), so the functions fail on table privileges. Not served. | catalog | Extension default (pg_durable 0.2.8) |
| 6 | Low | RLS disabled on tables in unserved schemas: inventory (6/6, including `bridge_secret`, `item`, `account_security`), gh (4/4), `wallet.firecracker_deployment` and `wallet.firecracker_hold`, `df._worker_epoch` | No anon or authenticated grants and no schema USAGE, so they are unreachable today. They become fully readable the moment someone adds a grant or USAGE, because nothing at the row level stops it. | `relrowsecurity=f`; grants held only by service_role and store_api_owner | 20260518091000_inventory_schema_init.sql, 20260523033933_gh_issue_cache_init.sql, 20260516094908_wallet_firecracker_billing.sql |
| 7 | Low | `graphql_public.graphql` (pg_graphql 1.6.2) | The `/graphql/v1` gateway route rewrites to `/rpc/graphql`, and anon can call it. Introspection (`__schema`, `__type`) is rejected as an unknown field. Only `{ __typename }` resolves, so no tables are reflected for anon today. No client in the repo calls `/graphql/v1`. Default privileges in `graphql` and `graphql_public` give anon and authenticated `arwdDxtm` on future tables. | anon POST returned 200 for `__typename` and errors for introspection | Supabase image default; kube/supabase-gateway/manifests/routes.yaml:174-194 |
| 8 | Info | Served schemas with no anon/authenticated USAGE: rentearth, mc, gh, authz, tracker | PostgREST lists them, but every request fails (`42501 permission denied for schema`, or PGRST205 for gh/authz). The rentearth `authenticated` SELECT policies (`chunk_modifications` and `world_config` `USING true`; per-owner policies on the character tables) are dormant: there is no table grant and no USAGE. | anon probes: rentearth, mc, tracker → 401 / 42501; gh, authz → 404 / PGRST205 | — |

## Proposed fixes (not applied)

```sql
-- 1. Stop exposing the pair oracle. The friendships policy is its only legitimate caller.
--    Pick one of these options.
--    1a. Drop the clause. service_block already deletes the friendship row, so
--        "friendship exists while peer has blocked me" cannot happen.
ALTER POLICY friendships_participant_read ON profile.friendships
  USING ((SELECT auth.uid()) IN (low_user_id, high_user_id));
REVOKE EXECUTE ON FUNCTION profile.is_blocked_by(uuid, uuid) FROM authenticated;
--    1b. If the clause has to stay, move the helper to a schema that is not served
--        (for example a new profile_private schema with USAGE granted to authenticated)
--        and pin the blocked side to auth.uid() so it is not a general pair oracle:
--        CREATE FUNCTION profile_private.peer_blocked_me(p_peer uuid) ... WHERE blocker_id = p_peer AND blocked_id = auth.uid()
--    Whichever is chosen, also decide whether user_id_for_username should stay callable over RPC:
REVOKE EXECUTE ON FUNCTION profile.user_id_for_username(text) FROM authenticated;  -- the proxies run as owner and do not need it

-- 2.
REVOKE EXECUTE ON FUNCTION forum.is_staff(uuid) FROM authenticated;
--    If RLS policies call it, replace the call with forum.is_staff((SELECT auth.uid())) behind a zero-arg wrapper.

-- 3.
REVOKE ALL ON ALL TABLES IN SCHEMA net FROM PUBLIC, anon, authenticated;
REVOKE EXECUTE ON ALL FUNCTIONS IN SCHEMA net FROM PUBLIC, anon, authenticated;
REVOKE USAGE ON SCHEMA net FROM anon, authenticated;

-- 4.
REVOKE ALL ON ALL TABLES IN SCHEMA supabase_functions FROM anon, authenticated;
REVOKE USAGE ON SCHEMA supabase_functions FROM anon, authenticated;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA supabase_functions
  REVOKE ALL ON TABLES FROM anon, authenticated;

-- 5.
REVOKE USAGE ON SCHEMA _duroxide FROM anon, authenticated;
REVOKE EXECUTE ON ALL FUNCTIONS IN SCHEMA _duroxide FROM PUBLIC, anon, authenticated;
REVOKE SELECT ON _duroxide._worker_ready FROM PUBLIC;

-- 6. Deny-by-default RLS. service_role bypasses RLS. store_api_owner needs a policy before this lands.
ALTER TABLE inventory.item               ENABLE ROW LEVEL SECURITY;
ALTER TABLE inventory.account_security   ENABLE ROW LEVEL SECURITY;
ALTER TABLE inventory.bridge_request     ENABLE ROW LEVEL SECURITY;
ALTER TABLE inventory.bridge_receipt     ENABLE ROW LEVEL SECURITY;
ALTER TABLE inventory.bridge_secret      ENABLE ROW LEVEL SECURITY;
ALTER TABLE inventory.transition         ENABLE ROW LEVEL SECURITY;
ALTER TABLE gh.issue ENABLE ROW LEVEL SECURITY;  -- and comment_mirror, issue_event, requeue_audit
ALTER TABLE wallet.firecracker_deployment ENABLE ROW LEVEL SECURITY;
ALTER TABLE wallet.firecracker_hold       ENABLE ROW LEVEL SECURITY;
-- Check store_api_owner's INSERT/SELECT on inventory first: it is not BYPASSRLS
-- and would need an explicit policy.

-- 7. No client uses it.
REVOKE EXECUTE ON FUNCTION graphql_public.graphql(text, text, jsonb, jsonb) FROM anon;
-- Optionally do the same for authenticated, or drop the /graphql/v1 HTTPRoute.
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA graphql_public REVOKE ALL ON TABLES FROM anon, authenticated;

-- 8. Hygiene: drop rentearth, mc, gh, authz and tracker from PGRST_DB_SCHEMAS (or keep them
--    without USAGE). The served-schema list then says what is actually reachable.
```

## Checked and intentional (not flagged)

- **Storage.** There are 0 buckets and 0 objects, and `storage.objects` and `storage.buckets` have no policies. anon and authenticated hold table grants, but RLS is on with nothing permitted (anon probe: 200, 0 rows). There is no public bucket and nothing can be listed or overwritten. All storage helper functions are SECURITY INVOKER.
- **Wallet, KHash and credits.** `proxy_wallet_*`, `proxy_market_*`, `proxy_store_*`, `proxy_inventory_*` and `proxy_purchase_lot` / build / demolish are all bound to `auth.uid()`:
  - The service layer rejects self-buy and self-bid.
  - It checks `seller_account` on cancel and that the seller owns the item before listing.
  - It checks qty ≤ held qty and price > 0, and requires `min_bid ≤ buy_now`.
  - It guards coupon owner and status, and stock and overflow on physical orders.
  - MFA (aal2) gates are read from the signed JWT.
  - The legacy `proxy_market_create_listing` raises unconditionally.
- **Anon read-only RPCs:** `proxy_market_list_active_readonly`, `proxy_market_listing_detail_readonly`, `proxy_store_catalog_readonly`, `proxy_store_product_detail_readonly`. They are the storefront. Bidder identity is redacted; `seller_account` (a wallet uuid) and variant `stock` are shown by design.
- **API tokens:** `get/delete/toggle/list_api_token` are filtered by `auth.uid()`. `set_api_token` is disabled unless the role is service_role.
- **profile proxies** (`proxy_friend_*`, `proxy_block`, `proxy_unblock`, `proxy_add_username`) all use `auth.uid()`. `blocks` and `friendships` RLS lets you read only your own rows. The `service_*` and username/reservation functions are not executable by anon or authenticated.
- **staff and mail:** authenticated has USAGE but neither schema is served. `staff.proxy_*` check `auth.uid()` and permission bits. `mail.messages` is restricted to `user_id = auth.uid()`.
- **Definer functions in wallet, inventory, store, mc, private, referral, gh, authz:** none is executable by anon or authenticated, apart from trigger functions (which cannot be called directly) and `wallet.proxy_ensure_user_account`, which uses `auth.uid()` and is unreachable because wallet has no USAGE.
- **Search paths:** every SECURITY DEFINER function in scope has a pinned `search_path` (`''`).
- **Views:** the only views anon or authenticated can SELECT are `forum.public_user_profiles` and `forum.thread_tags_resolved`. Both are owner-run, without security_invoker, and are deliberate public projections; they belong to the forum audit. The `public.matview_*` views are not granted.
- **Default privileges:** the default ACLs granting anon and authenticated full rights in `public`, `storage`, `graphql` and `graphql_public` are for objects owned by `supabase_admin` only. Tables created by `postgres` through dbmate do not inherit them.
- **Logins:** anon, authenticated and store_api_owner are NOLOGIN, and none has BYPASSRLS.

## Not done or not verifiable read-only

- Finding 1 was not exercised as an authenticated user. Reachability rests on catalog grants plus the PGRST_DB_SCHEMAS list.
- Migration 20261113020000 is not in this checkout, so overlap with today's fixes was judged from the brief.

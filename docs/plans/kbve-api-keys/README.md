---
audited: 2026-11-26
status: done
issues: [38]
---

# kbve-api-keys — 2026-11-19

Tracked in [#38](https://gitlab.com/kbve/workspace/-/work_items/38); the plan goes when it closes.

GitLab #38, under the herbmail agent roadmap #45. A KBVE account key: long-lived,
scoped, revocable, issued once and accepted by every KBVE service. Mail is the
first consumer: it is what lets a person's agent use their herbmail inbox without
borrowing an hour-long session token.

## Constraints from what is already there

| Fact | Evidence | Consequence |
| --- | --- | --- |
| Mail's read RPCs need a real identity at the database: `public.herbmail_*` are `auth.uid()` wrappers over `mail.*(p_user_id, …)`, which are revoked from everyone, service_role included | `schemas/sql/dbmate/migrations/20260914120000_mail_reads_auth_uid.sql:31-68,93-236` | A key cannot be turned into a service-role call with a `p_user_id` without undoing that migration's threat model (a leaked service key reads every mailbox) |
| Only GoTrue should hold signing material; the HS256 secret is being contained and rotated | `docs/plans/jwt-signing-secret-containment/README.md` | No service, `jedi` included, mints user JWTs from a key |
| `jedi::jwt_cache::JwtCache` verifies by asking GoTrue `/auth/v1/user` and requires a JWT `exp` | `crates/jedi/src/auth/jwt_cache.rs:190-269` | An opaque key needs its own resolver beside it, not a change inside it |
| Every Rust service authenticates through `jedi` (mail, profile, forum, wallet, ballot, bbs, workflows, dashboard-proxy) | `jwt_cache` callers | One resolver in `jedi` reaches all of them |
| PostgREST exposes request headers to SQL as `request.headers` | PostgREST v16 (`kube/postgrest/manifests/postgrest-deployment.yaml`) | The database itself can resolve a key sent as a header |
| `vault/api_tokens.sql` stores users' third-party secrets reversibly in Vault | `schemas/sql/schema/vault/api_tokens.sql:28-64` | Not reused: KBVE keys are verify-only and stored as hashes |

## Design: the key is resolved in the database

**Format.** `kbve_` + 8 hex characters (the public key id) + `_` + 24 random
bytes as URL-safe base64 (32 characters, 192 bits). The id is shown in lists so
a person can tell keys apart; the whole string is shown once.

**Storage.** `apikeys.keys(id, user_id, name, key_id, key_hash, scopes text[],
created_at, last_used_at, expires_at, revoked_at)`. Only `sha256(key)` is stored:
keys are 192 bits of randomness, so a fast hash is enough and lookup is an index
hit. RLS on, no policies; reachable only through definer functions.

**One resolver.** `apikeys.caller(p_scope text) returns uuid`, SECURITY DEFINER:

1. `auth.uid()` if the request carries a session JWT (every existing caller).
2. Otherwise the `x-kbve-key` request header: hash it, find a live row, check
   `p_scope = ANY(scopes)`, bump `last_used_at` at most once a minute, return
   `user_id`.
3. Otherwise raise `28000` (PostgREST answers 401).

An RPC that wants keys replaces `(SELECT auth.uid())` with
`apikeys.caller('mail:read')` and is granted to `anon` as well as `authenticated`;
the key, not the role, is the credential. Mail's six read wrappers are the first.
A stolen service key still reads no mailbox, and nothing new can sign a token.

**Management RPCs.** `apikeys.create(p_name, p_scopes) returns (id, key)`,
`kbve_api_key_list()`, `kbve_api_key_revoke(p_id)`: identity from `auth.uid()`
only, so a key cannot mint or revoke keys. Exposed as `public.kbve_api_key_*`.

**`jedi`.** `jedi::api_key`:
- `is_api_key(&str)` by prefix;
- `ApiKeyResolver::resolve(key, scope) -> Caller { user_id, username, scopes }`,
  calling a `public.kbve_api_key_resolve(p_scope)` RPC with the key in
  `x-kbve-key` (anon `apikey`), cached by `sha256(key)` for 60 s, so revocation
  takes effect within a minute;
- `extract_request_token` unchanged; services branch on `is_api_key`.

**Services.**
- `services/mail`: `authenticate` accepts a key with the scope its route needs
  (`mail:read` for reads, `mail:send` for send). Reads forward the key as
  `x-kbve-key` instead of a bearer; send keeps its service-role `p_user_id` path
  with the resolved id. The send rate limit stays keyed by user.
- **No profile-service routes.** The management RPCs are granted to
  `authenticated` and derive the user from `auth.uid()`, so a browser calls them
  through the droid `SupabaseGateway.rpc()` every site already runs, and a
  script calls PostgREST directly. A service in between would be a second copy.

**Scopes.** `mail:read`, `mail:send` first. A service adds its own when it
adopts `apikeys.caller`.

**Surfaces.** A shared keys panel in `packages/astro`, rendered on herbmail
/profile (mail scopes, "give your agent a key") and the kbve.com dashboard (all
scopes). The agent guide and prompt switch from the session token to a key in
the same change.

## Phases

1. **Migration** `kbve_api_keys`: schema, table, `apikeys.caller`, management and
   resolve RPCs, mail read wrappers moved to `apikeys.caller('mail:read')` and
   granted to anon. Migration test beside it. Applied with the manual
   `dbmate-up` job (kilobase-prod). Existing session callers are unaffected:
   `apikeys.caller` returns `auth.uid()` first.
2. **`jedi::api_key`** with unit tests.
3. **Mail** accepts keys (reads via header, send via resolved id) + tests.
4. **Surfaces**: shared panel, herbmail profile, kbve dashboard, docs and prompt.

Each phase ships on its own; 3–4 do nothing until 1 is applied.

## Out of scope

Per-key IP allowlists, key expiry UI (column exists, set later), OAuth for MCP
(#41), webhooks (#39).

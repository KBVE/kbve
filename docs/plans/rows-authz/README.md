---
audited: 2026-11-26
status: not-started
issues: [133]
---

# rows — public route classification and authz plan

Tracked in [#133](https://gitlab.com/kbve/workspace/-/work_items/133).

Decision document for work item #2 (rows section). No code changes yet. Paths are
repo-relative; line numbers are at `17f0a61c`.

## Where things stand

Issue #2 was written against an older tree. Its line numbers (for example
`management.rs:1866`; the file is 120 lines) no longer match, and two commits since
then closed most of its rows items:

- `75c47ec6`: `RestartGameServer` and `RestartFleet` need the operator bearer and
  fail closed. `RemoveCharacter` deletes only the session user's own character.
  Both set-selected-character routes refuse another user's character. gRPC
  `RemoveCharacter` needs the service key.
- `17f0a61c`: the HTTPRoute is now an Exact-path allowlist
  (`kube/rows/tenants/base/routing.yaml:27-89`). Instance, persistence, ability,
  zone, global-data, system, admin and fleet-restart routes return 404 from the
  internet. `ByName`, `GetPlayerGroupsCharacterIsIn` and WS `get_character` check
  ownership. `/api/Users` (admin) needs the operator bearer.

`require_customer_guid` (`services/rows/src/middleware.rs:16`) still checks only the
tenant: it compares a header the client ships against `config.customer_guid`. It
is the only gate on every route marked "GUID only" below. On 4322 those routes are
reachable by any in-cluster caller, every GameServer included, and a
NetworkPolicy cannot filter by path (`services/rows/CLAUDE.md`).

The gates rows has today:

| Gate | Where | Proves |
| --- | --- | --- |
| GUID | `middleware.rs:16` | right tenant, not who the caller is |
| session | `service/auth.rs:82` `resolve_session` | holds a live `userSessionGUID` (player) |
| `confirm_login` | `service/auth.rs:154,171` → `AuthIdentity` (`service/mod.rs:28`) | service key > Supabase bearer > session |
| owner | `service/instances.rs:153` `verify_character_owner` | character is the caller's; **legacy NULL-owner characters pass** |
| owner (strict) | `service/characters.rs:84-100` | the same, but NULL owner is refused (delete only) |
| service key | `rest/mod.rs:33` `require_service_key` | holds the UE dedicated-server key (`SUPABASE_SERVICE_KEY_HASH`) |
| operator | `rest/mod.rs:59` `require_operator_token` → `rest/system.rs:65` | holds `ROWS_FLEET_RESTART_TOKEN`; fails closed when unset |

## 1. Route table

The router is assembled in `services/rows/src/rest/mod.rs:74-99`, `ws.rs:28` and
`grpc.rs:618`, then merged in `main.rs:201-203`. "Pub" means the path is on the
`api-beta.chuckrpg.com` HTTPRoute. Every REST route except `/`, `/health`,
`/ready` and `/ws` is also behind `require_customer_guid`, so "GUID" in the gate
column is in addition to anything else listed.

Classes: **public-read**, **player** (signed-in), **owner** (owns the object),
**operator** (staff/service only), **not-public**. A route marked ✅ already has
the gate its class needs.

### Public (on the HTTPRoute)

| Method | Path | Handler | Reads / writes | Current gate | Class |
| --- | --- | --- | --- | --- | --- |
| GET | `/` | `rest/mod.rs:104` | static JSON | none | public-read ✅ |
| GET | `/health` | `rest/mod.rs:114` | in-memory snapshot: versions, session/instance counts | none | public-read ✅ (the launcher reads `unreal_version`) |
| GET | `/api/System/Status` | `rest/auth.rs:255` | constant `true` | GUID | public-read ✅ |
| POST | `/api/Users/ExternalLoginAndCreateSession` | `rest/auth.rs:108` | verifies the Supabase JWT, finds or creates `users`, creates a session | GUID + JWT | public auth entry point ✅ |
| POST | `/api/Users/LoginAndCreateSession` | `rest/auth.rs:81` | legacy email/password login; writes `usersessions` | GUID + throttle | **not-public** (see §3 step 1) |
| POST | `/api/Users/RegisterUser` | `rest/auth.rs:275` | creates a local password account with an unverified email | GUID | **not-public** |
| POST | `/api/Users/Logout` | `rest/auth.rs:317` | deletes the session | GUID + body session GUID | player ✅ |
| GET | `/api/Users/GetUserSession` | `rest/auth.rs:151` | session + user row (name, email, role) | GUID + query session GUID | player ✅ |
| POST | `/api/Users/GetAllCharacters` | `rest/auth.rs:176` | the session user's characters | GUID + session | player ✅ |
| POST | `/api/Users/CreateCharacter` | `rest/auth.rs:341` | inserts a character for the session user | GUID + session | player ✅ |
| POST | `/api/Users/CreateCharacterUsingDefaultCharacterValues` | `rest/auth.rs:409` | same, seeded from a default set | GUID + session | player ✅ |
| POST | `/api/Users/SetSelectedCharacterAndGetUserSession` | `rest/auth.rs:444` | updates `usersessions.selectedcharactername`, returns session + character | GUID + session + owner | owner ✅ (NULL-owner gap) |
| POST | `/api/Users/UserSessionSetSelectedCharacter` | `rest/auth.rs:460` | same write, returns a bare flag | GUID + session + owner | owner ✅ (NULL-owner gap) |
| POST | `/api/Users/RemoveCharacter` | `rest/auth.rs:375` | deletes the character | GUID + session + strict owner | owner ✅ |
| POST | `/api/Users/GetServerToConnectTo` | `rest/auth.rs:205` | reads the character, may allocate a GameServer (Agones), returns IP:port | GUID + `confirm_login` + owner (`service/instances.rs:31`) | owner ✅ (NULL-owner gap) |
| POST | `/api/Users/GetPlayerGroupsCharacterIsIn` | `rest/auth.rs:496` | the character's group memberships | GUID + `confirm_login` + owner | owner ✅ (NULL-owner gap) |
| POST | `/api/Characters/ByName` | `rest/auth.rs:235` | full character row, email included | GUID + `confirm_login` + owner | owner ✅ (NULL-owner gap) |
| POST | `/api/Characters/GetDefaultCustomData` | `rest/auth.rs:534` | default custom-data set (game config) | GUID | public-read ✅ |
| GET | `/ws` | `ws.rs:59` | upgrade; per-method rows below | none (64 KiB / 120 s / 2048 cap) | see below |
| WS | `login` | `ws.rs:215` | legacy login | none | **not-public** |
| WS | `get_session` | `ws.rs:232` | session + user row | session GUID | player ✅ |
| WS | `get_all_characters` | `ws.rs:248` | the session user's characters | session | player ✅ |
| WS | `get_character` | `ws.rs:264` | character row | `confirm_login` + owner | owner ✅ (NULL-owner gap) |
| WS | `update_position` | `ws.rs:280` | writes a character position | service key param | operator ✅ (does not belong on a public socket) |
| WS | `get_global_data` | `ws.rs:302` | global key/value | session or service key | player ✅ |
| WS | `set_global_data` | `ws.rs:313` | writes global key/value | service key param | operator ✅ (does not belong on a public socket) |
| gRPC | prefix `/kbve.rows.v1.PublicApiService` | none | **rows does not serve this package.** It serves `/rows.PublicApi/*` (`src/proto/rows.rs:470-710`); the `kbve.rows.v1` package exists only in `crates/kbve-proto`. The rule matches nothing rows answers. | — | see open questions |

### Cluster-internal only (not on the HTTPRoute)

| Method | Path | Handler | Reads / writes | Current gate | Class |
| --- | --- | --- | --- | --- | --- |
| GET | `/ready` | `rest/mod.rs:174` | DB ping | none | internal probe ✅ |
| POST | `/api/Instance/SetZoneInstanceStatus` | `rest/instances.rs:100` | writes `mapinstances` | GUID + service key | operator ✅ |
| POST | `/api/Instance/UpdateNumberOfPlayers` | `rest/instances.rs:466` | heartbeat write | GUID + service key | operator ✅ |
| POST | `/api/Instance/RegisterLauncher` | `rest/instances.rs:182` | writes `worldservers` | GUID + service key | operator ✅ |
| GET | `/api/Instance/StartInstanceLauncher` | `rest/instances.rs:226` | writes launcher state | GUID + service key | operator ✅ |
| POST | `/api/Instance/ShutDownInstanceLauncher` | `rest/instances.rs:268` | writes launcher state | GUID + service key | operator ✅ |
| POST | `/api/Instance/SpinUpServerInstance` | `rest/instances.rs:299` | allocates a GameServer | GUID + service key | operator ✅ |
| POST | `/api/Instance/ShutDownServerInstance` | `rest/instances.rs:338` | tears down an instance | GUID + service key | operator ✅ |
| POST | `/api/Instance/GetZoneInstancesForWorldServer` | `rest/instances.rs:138` | reads instances | GUID only | operator (service key) |
| POST | `/api/Instance/GetZoneInstance` | `rest/instances.rs:497` | reads one instance | GUID only | operator (service key) |
| POST | `/api/Instance/GetServerInstanceFromPort` | `rest/instances.rs:521` | reads an instance by port | GUID only | operator (service key) |
| POST | `/api/Instance/GetServerToConnectTo` | `rest/instances.rs:370` | same as the public form | GUID + `confirm_login` + owner | owner ✅ |
| POST | `/api/Instance/GetZoneInstancesForZone` | `rest/instances.rs:398` | reads instances for a map | GUID only | operator (service key) |
| POST | `/api/Instance/GetCurrentWorldTime` | `rest/instances.rs:429` | reads world time | GUID only | operator (service key) |
| POST | `/api/Instance/GetZoneAssignment` | `rest/instances.rs:548` | reads a launcher's assignment | GUID only | operator (service key) |
| POST | `/api/Characters/UpdateCharacterStats` | `rest/characters.rs:237` | writes stats | GUID + service key | operator ✅ |
| POST | `/api/Characters/UpdateAllPlayerPositions` | `rest/characters.rs:107` | bulk position write | GUID + service key | operator ✅ |
| POST | `/api/Characters/PlayerLogout` | `rest/characters.rs:268` | writes logout state | GUID + service key | operator ✅ |
| POST | `/api/Characters/GetByName` | `rest/characters.rs:58` | any character row, email included | GUID only | operator (service key) |
| POST | `/api/Characters/GetCustomData` | `rest/characters.rs:76` | any character's custom data | GUID only | operator (service key) |
| POST | `/api/Characters/AddOrUpdateCustomData` | `rest/characters.rs:195` | **writes any character's custom data** | GUID only | operator (service key); grouped with the reads by mistake (`characters.rs:29-43`) |
| POST | `/api/Status/GetCharacterStatuses` | `rest/characters.rs:292` | reads character statuses | GUID only | operator (service key) |
| POST | `/api/GlobalData/AddOrUpdateGlobalDataItem` | `rest/global_data.rs:45` | **writes global key/value** | GUID only | operator (service key); WS and gRPC already require it (`ws.rs:314`, `grpc.rs:548`) |
| GET | `/api/GlobalData/GetGlobalDataItem/{globalDataKey}` | `rest/global_data.rs:70` | reads global key/value | GUID only | player (WS and gRPC need a session) |
| POST | `/api/Abilities/GetCharacterAbilities` | `rest/abilities.rs:56` | reads abilities | GUID only | operator (service key) |
| POST | `/api/Abilities/AddAbilityToCharacter` | `rest/abilities.rs:82` | **writes abilities by character name** | GUID only | operator (service key) |
| POST | `/api/Abilities/RemoveAbilityFromCharacter` | `rest/abilities.rs:115` | **writes abilities** | GUID only | operator (service key) |
| POST | `/api/Abilities/UpdateAbilityOnCharacter` | `rest/abilities.rs:136` | **writes abilities** | GUID only | operator (service key) |
| POST | `/api/Abilities/GetAbilityBars` | `rest/abilities.rs:162` | reads ability bars | GUID only | operator (service key) |
| POST | `/api/Abilities/GetAbilityBarsAndAbilities` | `rest/abilities.rs:180` | reads both | GUID only | operator (service key) |
| GET | `/api/Abilities/GetAbilities` | `rest/abilities.rs:197` | static list | GUID only | public-read |
| POST | `/api/Zones/AddZone` | `rest/zones.rs:42` | **writes zone definitions and caps** | GUID only | operator (token) |
| GET/POST/PUT | `/api/Users` | `rest/management.rs:30,54,100` | list, create, edit tenant users | GUID + operator | operator ✅ |
| GET | `/api/System/FleetStatus` | `rest/system.rs:479` | Agones fleet detail | GUID only | operator (token) |
| GET | `/api/System/Health` | `rest/system.rs:512` | aggregated health | GUID only | operator (token) |
| GET | `/api/System/ActivePlayers` | `rest/system.rs:596` | in-world players **and their `user_session_guid`** (`system.rs:603,627`) | GUID only | operator (token); drop the session GUID |
| GET | `/api/System/InstanceLog` | `rest/system.rs:697` | instance events | GUID only | operator (token) |
| GET | `/api/System/DeploymentInfo` | `rest/system.rs:724` | config, tenant GUID, ports | GUID only | operator (token) |
| POST | `/api/System/ReportBuild` | `rest/system.rs:757` | seeds `deploy_state` / launcher target (plausibility-checked) | GUID only | operator (service key) |
| POST | `/api/System/RestartGameServer` | `rest/system.rs:850` | deletes a GameServer | GUID + operator (in handler) | operator ✅ |
| POST | `/api/System/RestartFleet` | `rest/system.rs:957` | scales the fleet to 0 | GUID + operator (in handler) | operator ✅ |
| POST | `/api/System/VerifyDeployment` | `rest/system.rs:1083` | **runs an allocate/deallocate smoke test** | GUID only | operator (token) |
| GET | `/fleet-restart/status` | `rest/system.rs:151` | drain counts | GUID only | operator; tolerable per the comment at `system.rs:36-41` |
| GET | `/fleet-restart/pending` | `rest/system.rs:218` | `deploy_state.rolled` | GUID only | operator; tolerable as above |
| POST | `/fleet-restart/trigger` | `rest/system.rs:255` | starts a fleet restart | GUID + operator (in handler) | operator ✅ |
| POST | `/fleet-restart/clear` | `rest/system.rs:432` | clears restart state | GUID + operator (in handler) | operator ✅ |

gRPC (`grpc.rs`; not publicly reachable today, as noted above): `PublicApi.Login` :90
and `Register` :113 are **not-public** (legacy). `GetCharacters` :138,
`GetAllCharacters` :229 and `CreateCharacter` :154 are player (session in the
body). `RemoveCharacter` :172 needs the service key. `GetServerToConnectTo` :195 is
owner. `InstanceManagement` :251, the `CharacterPersistence` writes :422-503,
`SetGlobalData` :544 need the service key. `GetZoneInstancesForWorldServer` :310
has no gate at all, not even the GUID, because gRPC skips the axum layer. It
returns only a flag. `GameServerHealth.HealthStream` :571 is ungated too, and it
**writes the player-count heartbeat** (`update_number_of_players`, :589), which is
the reaper's liveness signal. Both are operator.

## 2. What the client can present today

- **No client of the public API is in this repo.** `git grep` for
  `api-beta.chuckrpg.com`, `X-CustomerGUID` and `/api/Users/` outside
  `services/rows` finds only manifests and docs. The UE chuck client and the launcher
  are out of tree. `services/functions/deno/functions/ows/*.ts` take a
  `customer_guid` in the body but query Supabase directly and never call rows.
- From the rows side, the client sends:
  - `X-CustomerGUID`. It ships in the client, per `75c47ec6`, so treat it as public.
  - `userSessionGUID` in JSON bodies, or `session_guid` in WS params. This is the
    session bearer that login returns.
  - Optionally `Authorization: Bearer <Supabase JWT>`. `confirm_login` accepts it on
    `GetServerToConnectTo`, `ByName` and `GetPlayerGroupsCharacterIsIn`.
    `chuckrpg://` and `chuckrpg-launcher://` are GoTrue redirect targets
    (`kube/auth/manifests/supabase-gotrue-auth.yaml:53`), so the launcher does
    Supabase OAuth. Whether the UE client passes the JWT, or only the session
    GUID, is unknown.
- The session GUID is a UUIDv4 (`repo/users.rs:445`). Each login replaces the
  previous one, but **DB sessions never expire**: the 24 h eviction
  (`jobs.rs:1235-1242`) clears only the in-process cache, and `resolve_session`
  reloads from the DB (`service/auth.rs:87-103`).
- Auth rows can reuse:
  - Already in rows: `supabase::validate_jwt` (`supabase.rs:95`, HS256 + ES256 via
    `jedi::jwks::JwtVerifier`; `aud` deliberately not checked, `:103-105`),
    `confirm_login`/`AuthIdentity`, `verify_character_owner`,
    `require_service_key`, `require_operator_token`.
  - `kbve` crate, feature `gate-auth` (`crates/kbve/Cargo.toml:16`, adds only
    `lru`). It provides `StaffGate` (`crates/kbve/src/gate/auth.rs:169`, which calls
    the Supabase `is_staff` RPC with a self-minted service_role token, cached) and
    `extract_token` / `validate_token` / `Claims`. `services/metrics/src/auth.rs:100`
    `StaffAuth::require_staff` shows the pattern: accept role `service_role` or
    `supabase_admin`, otherwise require `is_staff(sub)`. rows already depends on
    `kbve` with no features (`services/rows/Cargo.toml:74`). The env it needs
    (`SUPABASE_URL`, `SUPABASE_JWT_SECRET`) is already set
    (`kube/rows/tenants/base/deployment.yaml`).

## 3. Proposed fix, smallest first

**0. Keep the allowlist; no operator route goes public.** `routing.yaml` already
exposes only player paths. Keep it Exact-match. Add a unit test in rows that parses
`routing.yaml` and fails if a listed path is missing from the router, or if it
lists anything under `/api/System/*` except `Status`, or under `/api/Instance/`,
`/api/Abilities/`, `/api/Zones/`, `/api/GlobalData/`, `/fleet-restart/`, or
`/api/Users` exactly.

**1. Take legacy local auth off the internet** (manifest only, then code).
Measure first. Per-path request counts are already exported by the prometheus
layer (`main.rs:198`), so check `rows-chuckrpg-beta` traffic on
`LoginAndCreateSession` and `RegisterUser`. If both are zero, delete their two
rules (`routing.yaml:44,50`). That also covers WS `login`, which can't be removed
by path. Then add a `ROWS_LEGACY_AUTH` flag (default off for chuckrpg) that
refuses REST, WS and gRPC login/register. Separately: legacy login is not
tenant-scoped (`repo/users.rs:18-23` matches on email alone), and the Supabase
re-key keeps the local `passwordhash` (`repo/users.rs:357-368`). Fix both before
the flag can be turned back on anywhere. **Breaks:** any client still on
email/password; it must move to `ExternalLoginAndCreateSession`.

**2. Fix or drop the gRPC rule.** Either change `routing.yaml:89` to
`/rows.PublicApi` (which also exposes `Login`/`Register` until step 1's flag
lands), or delete it. Nothing works through it today, so deleting it breaks
nothing.

**3. Close the GUID-only internal routes.** This is defense in depth against
anything inside the cluster that holds the GUID. Use only existing gates: move
routes between groups, no new types.

```rust
// rest/characters.rs — AddOrUpdateCustomData joins the `server` group (service key)
let server = Router::new()
    .route("/api/Characters/AddOrUpdateCustomData", post(add_or_update_custom_data))
    /* … existing writes … */
    .layer(middleware::from_fn_with_state(hs.clone(), super::require_service_key));

// rest/abilities.rs, rest/global_data.rs (set), rest/system.rs (ReportBuild):
//   split into a `server` group layered with super::require_service_key, as instances.rs:20-46 does.
// rest/zones.rs, rest/system.rs (FleetStatus, Health, ActivePlayers, InstanceLog,
//   DeploymentInfo, VerifyDeployment): add
    .layer(middleware::from_fn(super::require_operator_token))
//   under the existing require_customer_guid layer, as management.rs:18 does.
// grpc.rs:310 GetZoneInstancesForWorldServer, :571 HealthStream: require_service_key(&self.svc, &req)?
```

Also drop `user_session_guid` from the `ActivePlayers` response
(`system.rs:603,627`). **Breaks:** the UE dedicated server, if it calls abilities,
custom data, GlobalData set or `ReportBuild` without `x-service-key`. It already
sends the key on stats, positions and logout, so this is a header on more calls.
The kbve dashboard reads `FleetStatus` and `Health` (`75c47ec6` message) and must
send the operator bearer; it is the out-of-tree `registry.gitlab.com/kbve/workspace/kbve` image.
**Rollout:** log-only first. Add one wrapper that both gates use:

```rust
// rest/mod.rs
async fn enforce_or_log(rejected: Response, req: Request, next: Next) -> Response {
    if std::env::var("ROWS_AUTHZ_ENFORCE").as_deref() == Ok("true") { return rejected; }
    tracing::warn!(path = %req.uri().path(), "authz: would reject (log-only)");
    next.run(req).await
}
```

`require_service_key` / `require_operator_token` call it on their failure branch.
Ship with enforce off and watch the warn lines for a release, then flip
`ROWS_AUTHZ_ENFORCE=true` in `kube/rows/tenants/base/deployment.yaml` and
`kube/rows/manifests/rows-deployment.yaml`. Gates that already enforce today
(instances/characters writes, `/api/Users`, restart routes) must bypass the
wrapper, so that turning log-only on never loosens them.

**4. Expire sessions.** In `resolve_session` (`service/auth.rs:82`), refuse a DB
session whose `login_date` is older than a TTL (`ROWS_SESSION_TTL_SECS`, register
it in the config index). **Breaks:** players idle past the TTL have to log in
again. With Supabase that is silent, since the client refreshes its JWT and calls
`ExternalLoginAndCreateSession` again.

**5. Retire the NULL-owner allowance.** `verify_character_owner`
(`service/instances.rs:165-172`) lets any signed-in player select, connect to or
read a character with `userguid IS NULL`. Count those rows. Backfill them, or
leave them for strict-owner deletion. Then make the `None` arm return `Forbidden`.
**Breaks:** only the unclaimed legacy characters.

**6. Optional: staff JWT for operator routes.** Enable `kbve` `gate-auth` and
accept either the shared `ROWS_FLEET_RESTART_TOKEN` or a Supabase JWT that passes
`StaffGate::is_staff`. Verify the JWT with rows' own `SupabaseConfig.verifier`, so
there is one verifier. That puts a person's `sub` on every restart log line. It
needs the dashboard to forward the staff JWT.

**Should the HTTPRoute stop exposing operator routes?** It already does
(`17f0a61c`). The remaining operator-ish surface on the public host is the two
service-key WS methods (`update_position`, `set_global_data`). They are gated, but
the dedicated server reaches rows in-cluster, so they could be refused on `/ws`.
The catch is that rows cannot tell the gateway path from the in-cluster path
without the gateway adding a header (see open questions).

## 4. Open questions for the owner

1. Does the shipped UE client use `ExternalLoginAndCreateSession` only, or does it still call `LoginAndCreateSession`/`RegisterUser`/WS `login`?
2. Does the UE client send the Supabase JWT as `Authorization: Bearer`, or only `userSessionGUID`?
3. Should the gRPC rule be `/rows.PublicApi` (does any client speak gRPC to the public host?) or be deleted?
4. Does the UE dedicated server call abilities, `AddOrUpdateCustomData`, GlobalData set or `ReportBuild`, and does it send `x-service-key` on them?
5. Can the out-of-tree kbve dashboard send the operator bearer (or a staff JWT) on `FleetStatus`/`Health`?
6. What session TTL is acceptable for players?
7. How many characters still have `userguid IS NULL`, and can they be backfilled?
8. Is any Supabase user meant to be able to create an account in any tenant via external login (`app_metadata.customer_guid` is parsed but unused, `supabase.rs:116-121`)?
9. Should the gateway add a header (for example `x-rows-public: 1`) so rows can refuse service-key and operator calls arriving via the public host?
10. Is `api-prod.chuckrpg.com` meant to ship with the same allowlist, since it inherits `routing.yaml` when enabled?

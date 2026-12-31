---
audited: 2026-11-26
status: partial
issues: [132]
---

# jwt-signing-secret-containment — 2026-11-18

Tracked in [#132](https://gitlab.com/kbve/workspace/-/work_items/132).

Platform-audit tier 1 #5 ([platform-audit](../platform-audit/README.md)). The
Supabase HS256 secret (`kilobase/supabase-jwt`, property `secret`) is copied into
16 namespaces besides kilobase. The service_role key (property `service-key`) is
copied into 10. Anyone holding the secret can mint a `service_role` token, or a
user token for a staff account. Goal: **only GoTrue holds signing material.**
Everyone else verifies against the public JWKS, and the HS256 secret is rotated so
every leaked copy stops working.

Inventory is from the working tree plus a read-only `kubectl get` of
ExternalSecrets, Deployments, StatefulSets, Fleets and kilobase Roles on
2026-11-18. No secret values were read.

## Where we start

The asymmetric half already exists. Phases 0–2 of an earlier HS256→ES256 effort
landed without a plan doc.

| Fact | Evidence |
| --- | --- |
| GoTrue `v2.197.0` signs with **ES256**: `GOTRUE_JWT_KEYS` = `[EC P-256 sign+verify, oct HS256 verify-only]` | `kube/auth/manifests/supabase-gotrue-auth.yaml:26,144-148`; built by `kube/kilobase/gen-supabase-jwt-keys.sh` (the "jwks generator"), sealed in `kube/kilobase/manifests/sealed-supabase-jwt-keys.yaml` |
| GoTrue still loads `GOTRUE_JWT_SECRET` | `supabase-gotrue-auth.yaml:132-136` |
| JWKS is public and serves only the EC key: `kid 36b2959c-450e-4cc9-b609-73a6dbcaf1ef`, ES256, `key_ops:[verify]` | `curl https://supabase.kbve.com/auth/v1/.well-known/jwks.json` (also `api.kbve.com`); the OIDC discovery doc points `jwks_uri` there |
| User access tokens are ES256 | Inferred: the only `sign` key in `GOTRUE_JWT_KEYS` is the EC key, and Forgejo OIDC id_tokens work, which the manifest comment says needs ES256. To confirm, decode any session header and expect `alg ES256` and the kid above |
| **The anon key is HS256**, with no kid, `iss supabase`, `exp 1913169600` (2030-08). It ships in 7 bundles | `apps/kbve/web/src/lib/supa-config.ts`, `apps/memesh/web/src/lib/supa.ts`, `apps/herbmail/web/src/lib/supa.ts`, `apps/rareicon/web/astro/src/lib/supa.ts`, `apps/rareicon/game/src/net/signin.rs`, `apps/discordsh/web/src/lib/authBridge.ts`, `packages/rn/src/config.ts` |
| The service_role key is the same kind of static HS256 JWT | minted by `kube/kilobase/reseal-supabase-jwt-keys.sh` |
| The data plane already accepts both algorithms (Phase 1) | see the table below |
| Shared verifier: `jedi::jwks::JwtVerifier` checks HS256 when a secret is set and ES256 by kid with refresh. With `hs256_secret=None` it rejects HS256 | `crates/jedi/src/auth/jwks.rs:61,89-113,174-237` |
| JWKS-only precedent: the friendslop and kbve-mmorpg fleets carry only `SUPABASE_URL` | `kube/agones/friendslop/manifests/fleet.yaml:102-107` |

So HS256 is alive for four reasons only:

1. The static **anon key**.
2. The static **service_role key**.
3. **Self-minted service_role tokens** in kbve-gate and metrics.
4. **Stored service_role JWTs** minted with the secret, such as the Windmill variable `f/discordsh/axum_service_token` (`services/windmill/f/discordsh/store.ts:91`). Also the `automaton-key` property in `supabase-jwt`, which nothing in the tree reads.

### Supabase components (deployed versions)

| Component | Version | JWKS today | Config it uses | Still holds HS256 |
| --- | --- | --- | --- | --- |
| GoTrue | `supabase/gotrue:v2.197.0` | signer | `GOTRUE_JWT_KEYS` (private JWKS array; key_ops pick signer vs. verifier) | `GOTRUE_JWT_SECRET`, plus the oct entry in `JWT_KEYS` |
| PostgREST | `postgrest/postgrest:v16.5` | yes | `PGRST_JWT_SECRET` = JWKS `{keys:[oct, EC]}` from `supabase-jwt-vendor/postgrest-jwks` (`kube/postgrest/manifests/postgrest-deployment.yaml:52-58`) | oct key inside that JWKS |
| Storage | `supabase/storage-api:v1.84.23` | yes | `JWT_JWKS` (EC public) next to `JWT_SECRET` (`kube/storage-api/manifests/storage-api-deployment.yaml:63-80`) | `JWT_SECRET`, `PGRST_JWT_SECRET` (raw `supabase-jwt`) |
| Realtime | `supabase/realtime:v2.144.4` | yes | tenant `jwt_jwks` seeded from `API_JWT_JWKS` (`kube/realtime/manifests/seeds.exs:43-45`, `realtime-statefulset.yaml:82-90`) | `API_JWT_SECRET`, `JWT_SECRET`, `METRICS_JWT_SECRET`, and **`SECRET_KEY_BASE`, which is set to the JWT secret** (`realtime-jwt-external-secret.yaml:24`) |
| "kong" (Envoy Gateway) | `kube/supabase-gateway` | n/a | `apiKeyAuth` compares the `apikey` header to the stored anon and service keys as plain strings (`policies.yaml`, `apikeys-externalsecret.yaml`) | service key only, as a string; it never verifies a signature |
| Studio | `supabase/studio:2026.10.26` | n/a | `AUTH_JWT_SECRET`, `SUPABASE_SERVICE_KEY` (`kube/studio/manifests/supabase-studio-dashboard.yaml:77-82`) | yes. What Studio uses `AUTH_JWT_SECRET` for is unconfirmed (probably JWT-settings display and key generation) |
| Postgres (CNPG) | `postgres-cluster.yaml:230-235`, `backup-restore-test.yaml:185-189` | n/a | env `JWT_SECRET`, read by the supabase-postgres image into `app.settings.jwt_secret`. The tree has no SQL that reads it (`pgjwt` is installed, and no function calls `sign()`) | yes, probably unused |

Realtime caveat: `JWT_CLAIM_VALIDATORS={"iss":"supabase"}`
(`realtime-statefulset.yaml:102-103`), but GoTrue user tokens carry
`iss https://supabase.kbve.com/auth/v1`. Check whether signed-in Realtime joins
pass before Realtime loses HS256. If they do, the validator only applies to some
other path.

## 1. Holders of the signing secret (`supabase-jwt.secret`)

Each row gives the live namespace and workload, the env var, the ExternalSecret
line (`key: supabase-jwt` → `property: secret`), and the code path.

Use: **V** = verify only. **V+M** = verify, and also mints HS256 service_role
tokens. **S** = legitimate signer. **–** = rendered into the namespace but not
read. **?** = code not in this tree.

| # | ns / workload | env | ExternalSecret | Code | Use | Note |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | kilobase / supabase-auth (GoTrue) | `GOTRUE_JWT_SECRET`, `GOTRUE_JWT_KEYS` | direct secretKeyRef `supabase-gotrue-auth.yaml:132-148` | GoTrue | **S** | the owner |
| 2 | kilobase / postgrest | `PGRST_JWT_SECRET` (oct in JWKS) | `supabase-jwt-vendor` (sealed, `gen-supabase-jwt-vendor-jwks.sh`) | PostgREST | V | needs HS256 until anon and service keys are re-minted |
| 3 | kilobase / storage-api | `JWT_SECRET`, `PGRST_JWT_SECRET` | direct `storage-api-deployment.yaml:63-72` | storage-api | V | same |
| 4 | kilobase / realtime-prod | `API_JWT_SECRET`, `JWT_SECRET`, `METRICS_JWT_SECRET`, `SECRET_KEY_BASE` | `kube/realtime/manifests/realtime-jwt-external-secret.yaml:28` | realtime | V | decouple `SECRET_KEY_BASE` first |
| 5 | kilobase / supabase-studio | `AUTH_JWT_SECRET` | direct `supabase-studio-dashboard.yaml:82` | Studio | ? | test removal; Studio sits behind studio-gate |
| 6 | kilobase / studio-gate | `SUPABASE_JWT_SECRET` | direct `kube/studio/manifests/studio-gate-deployment.yaml:76` | `crates/kbve/src/gate` | **V+M** | authz `authz.is_superadmin` |
| 7 | kilobase / functions (edge) | `JWT_SECRET` | `kube/functions/manifests/functions-externalsecret.yaml:28` | `services/functions/deno/functions/main/index.ts:12-24,66-69`; `_shared/supabase.ts:17,40-63` | V | forwarded to **every** worker (`main/index.ts:184-190`) |
| 8 | kilobase / postgres (CNPG) + backup-restore-test | `JWT_SECRET` | direct | image GUC | – | confirm `current_setting('app.settings.jwt_secret', true)` is unused, then drop |
| 9 | argocd / argocd-gate | `SUPABASE_JWT_SECRET` | `kube/argocd/manifests/argocd-gate-externalsecret.yaml:55` | gate | **V+M** | `forum.is_staff` |
| 10 | forgejo / forgejo-gate | same | `kube/forgejo/manifests/forgejo-gate-externalsecret.yaml:55` | gate | **V+M** | |
| 11 | monitoring / grafana-gate | same | `kube/monitoring/manifests/grafana-gate-externalsecret.yaml:55` | gate | **V+M** | |
| 12 | longhorn-system / longhorn-gate | same | `kube/storage/manifests/longhorn-gate-externalsecret.yaml:55` | gate | **V+M** | |
| 13 | windmill / windmill-gate | same | `kube/windmill/manifests/windmill-externalsecret.yaml:80` | gate | **V+M** | |
| 14 | kbve / metrics | `SUPABASE_JWT_SECRET` | `kube/kbve/manifests/kbve-externalsecret.yaml:49` (`supabase-shared`) | `services/metrics/src/auth.rs:14-66` | **V+M** | builds a gate `StaffGate` (`auth.rs:30`) and accepts `service_role` callers (`auth.rs:103`) |
| 15 | kbve / kbve-forum | `SUPABASE_JWT_SECRET` | same | `services/forum/src/main.rs:83` → `JwtVerifier::from_env` | V | |
| 16 | kbve / kbve-wallet | `SUPABASE_JWT_SECRET` | same | `services/wallet/src/main.rs:124` | V | |
| 17 | kbve / jobboard | `SUPABASE_JWT_SECRET` | same | `apps/jobboard/server/src/state.rs:47-72` | V | JWKS derived from the default `SUPABASE_URL` |
| 18 | kbve / kbve-deployment (axum-kbve) | `SUPABASE_JWT_SECRET` | same | `registry.gitlab.com/kbve/workspace/kbve:1.0.296`, a copy of the image built from KBVE/kbve; `crates/kbve/src/authentication.rs:626-648` is HS256-only | ? | needs its owner; the HS256-only decode will break on ES256 user tokens |
| 19 | kbve / kbve-bbs, kbve-profile, kbve-workflows | – | same Secret object | none | – | the secret sits in their Secret object but is not mounted |
| 20 | irc / irc-gateway | `JWT_SECRET` | `kube/irc/manifests/irc-gateway-externalsecret.yaml:50` | `services/chat/src/auth/jwt.rs:86-121` | V | signs ergo logins with its **own** `ergo-jwt-key` (`services/chat/src/gateway/sasl.rs:37-49`), the pattern to copy |
| 21 | mail / mail | `SUPABASE_JWT_SECRET` | `kube/mail/manifests/mail-externalsecret.yaml:51` | `services/mail/src/transport/supa.rs:49-61` | V | |
| 22 | rows / rows, rows-chuckrpg-beta / rows | `SUPABASE_JWT_SECRET` | `kube/rows/manifests/externalsecret.yaml:116`, `kube/rows/tenants/base/secrets.yaml:128` | `services/rows/src/supabase.rs:18-45,101-120` | V | |
| 23 | rareicon / rareicon-server fleet | `SUPABASE_JWT_SECRET` | `kube/rareicon/manifests/supabase-externalsecret.yaml:68` | `apps/rareicon/server/src/account.rs:126-142` | V | |
| 24 | arpg / arpg-server fleet (held at 1 by its autoscaler) | `SUPABASE_JWT_SECRET` | `kube/agones/arpg/manifests/external-secrets.yaml:67` | `registry.gitlab.com/kbve/workspace/arpg-server`, `apps/arpg/server/src/auth.rs` | V | live. Remove the env and ES line only once a release after 0.1.30 is deployed: without the secret, 0.1.30 falls back to `/auth/v1/user` or, with no anon key, accepts any token |
| 25 | cryptothrone | none: ExternalSecret deleted (#131) | – | `cryptothrone-web` serves files | – | done |
| 26 | memes | rendered as `jwt-secret` | `kube/memes/manifests/memes-externalsecret.yaml:44` | `memes-deployment.yaml` does not read it | – | |
| 27 | herbmail | rendered | `kube/herbmail/manifests/herbmail-externalsecret.yaml:44` | the deployment reads only the service key | – | |
| 28 | rentearth | rendered | `kube/rentearth/manifests/rentearth-externalsecret.yaml:44` | no consumer: axum-rentearth reads `axum-rentearth-secrets` | – | |
| 29 | herbmail-game | — | `kube/agones/herbmail/manifests/external-secrets.yaml:60` | namespace not live; `apps/herbmail/server` has no JWT code | – | delete |

**Tally of the 23 code-reading holders (rows 1–7 and 9–25):**

- **12 verify-only:** postgrest, storage, realtime, functions, forum, wallet, jobboard, irc-gateway, mail, rows (2 instances), rareicon, arpg.
- **7 verify-and-mint:** the six gates (the task said five; studio-gate is the sixth) and metrics.
- **1 signer:** GoTrue.
- **3 unknown:** Studio, axum-kbve, cryptothrone.

Rows 8, 19 and 26–29 are holders with no reader.

**RBAC widens this further.** Kubernetes cannot grant read access to one key of a
Secret. Every SecretStore that reads *only* `anon-key` or `service-key` still
`get`s the whole `supabase-jwt`, `secret` included. That covers these Roles:
`kilobase-secrets-reader-for-discord` (15 ESO service accounts), the five
`*-gate-supabase-access` Roles, `discordsh-supabase-access`,
`supabase-jwt-reader-for-agones`, `forgejo-oauth-register-kilobase-access` (the
job reads `service-key`, `kube/forgejo/manifests/forgejo-oauth-register-job.yaml:110`)
and `postgrest-role`. `backup-restore-test` gets and lists **every** kilobase
Secret, including `supabase-jwt-keys`, which holds the ES256 private key.

## 2. Holders of the service_role key (`supabase-jwt.service-key`)

| ns / workload | env | ExternalSecret | Use | Needs RLS bypass? |
| --- | --- | --- | --- | --- |
| kilobase / storage-api | `SERVICE_KEY`, `SERVICE_ROLE_KEY` | direct `storage-api-deployment.yaml:51-60` | Supabase internal | yes (component) |
| kilobase / supabase-studio | `SUPABASE_SERVICE_KEY` | direct | admin UI | yes (staff-gated) |
| kilobase / realtime-prod | none: removed, realtime never read it | – | – | done |
| kilobase / supabase-gateway | apiKeyAuth credentials | `kube/supabase-gateway/manifests/apikeys-externalsecret.yaml:28,51` | string compare | n/a, holds it by design |
| kilobase / functions | `SUPABASE_SERVICE_ROLE_KEY` | `functions-externalsecret.yaml:36` | `createClient(service)` → `service_*` RPCs in discordsh, discord-*, gh-*, forum, guild-vault, irc, mc, meme, ows, user-vault, vault-reader (count from grep) | mostly no. `service_*` RPCs need EXECUTE, not BYPASSRLS. Not used by argo, logs, health |
| kbve / kbve, kbve-forum, kbve-wallet, kbve-bbs, kbve-profile, kbve-workflows | `SUPABASE_SERVICE_ROLE_KEY` | `kbve-externalsecret.yaml:57` | `jedi::supabase::SupabaseConfig` → schema-scoped `service_*` RPCs (forum: `service_create_thread…`; workflows: `service_run_*`; profile: `service_add_username`; wallet: `/rest/v1/rpc`) | no, one schema each |
| discordsh / kbve-ballot | `SUPABASE_SERVICE_ROLE_KEY` | `kube/discordsh/manifests/ballot-externalsecret.yaml:29` | `service_cast_vote`, `service_*listing*`… | no |
| discordsh / discordsh-web (and `discordsh-bot` in the discordsh-bot ns) | `SUPABASE_SERVICE_ROLE_KEY` | `discordsh-externalsecret.yaml:47` | bot: `service_*profile*`, and direct `/rest/v1/cluster_management` and `username_banlist` | partly. The direct table reads want a narrow role with SELECT on those two tables |
| mail / mail | `SUPABASE_SERVICE_ROLE_KEY` | `mail-externalsecret.yaml:47` | `transport/supa.rs:111`, `hooks.rs:177` RPCs | no. `mail_discord` already shows the narrow pattern |
| memes / memes | `SUPABASE_SERVICE_ROLE_KEY` | `memes-externalsecret.yaml:52` | `apps/memesh/server/src/api.rs:45-70` posts to edge fn `/functions/v1/meme` with a service_role bearer | no. A function-scoped bearer is enough |
| herbmail / herbmail | `SUPABASE_SERVICE_ROLE_KEY` | `herbmail-externalsecret.yaml:52` | ghcr image | ? |
| arc-runners / mc-fabric fleet | `SUPABASE_SERVICE_ROLE_KEY`, `WALLET_SERVICE_JWT` | `kube/agones/mc/manifests/supabase-external-secret.yaml:103` | wallet RPCs from the Java plugin (not in this tree) | no, wallet `service_*` only |
| irc / irc-gateway, arpg, cryptothrone, rentearth | rendered, not read (cryptothrone `envFrom` aside) | ES lines above | – | drop it |
| windmill | Windmill variable `f/discordsh/axum_service_token` | not kube | calls axum-kbve | needs re-minting at rotation |

Since [#81](https://gitlab.com/kbve/workspace/-/work_items/81), the herbmail row's image is
`registry.gitlab.com/kbve/workspace/herbmail:0.1.11`, built from `apps/herbmail`
(`herbmail-deployment.yaml:40`).

**Only storage-api and Studio truly need BYPASSRLS.** Every other caller goes
through `SECURITY DEFINER` `service_*` RPCs, so it needs EXECUTE on one schema's
RPCs and nothing more. Two existing models fit:

- `store_api_owner` (`schemas/sql/dbmate/migrations/20260709180000_store_privilege_hardening.sql:1-35`): the table owner is split from the API role.
- `mail_discord` (`20261002120000_mail_discord_reader.sql:1-40`): one login, one schema, every call audited.

The narrow replacement for the service key:

- **A `svc_<service>` PostgREST role per service.** Each role is NOLOGIN and NOINHERIT, granted to `authenticator`, with `USAGE` on its schema and `EXECUTE` on its `service_*` functions only.
- **A long-lived ES256 JWT `{role: svc_<service>}` for each role.** Mint it once, offline, with GoTrue's EC key (the same procedure as `reseal-supabase-jwt-keys.sh`). Seal it into that service's namespace only.
- **Gradual move-over.** The `service_*` grants keep `service_role` during the move, so each service can switch on its own schedule.

## 3. Who legitimately mints, and the narrow alternative

| Minter | What it mints | Why | Alternative |
| --- | --- | --- | --- |
| GoTrue | user access tokens, OIDC id_tokens | it is the IdP | keep. Rotate the EC key by adding a second key (verify-only, then sign) to `GOTRUE_JWT_KEYS` |
| `custom_access_token_hook` (`GOTRUE_HOOK_CUSTOM_ACCESS_TOKEN_URI`) | claims only; GoTrue signs | — | nothing to change |
| kbve-gate ×6: `StaffGate::service_bearer` (`crates/kbve/src/gate/auth.rs:221-246`) | 10-minute HS256 `{role: service_role, iss: supabase}` | to call `forum.is_staff(p_user_id)` / `authz.is_superadmin(p_user_id)` (`auth.rs:273-285`) | **Forward the user's own, already verified, token** and call a self predicate on `auth.uid()`. `public.is_staff()` already exists and is granted to `authenticated` (`20260307210000_staff_schema_init.sql:682-703`). Add `authz.self_is_staff()` / `authz.self_is_superadmin()` granted to `authenticated`. They answer only for the caller, so there is no enumeration oracle, which is what the `authz` header comment worried about (`20260623000000_authz_gate_predicates.sql:36-41`). The gate then mints nothing |
| metrics (`services/metrics/src/auth.rs:30`) | same, via `StaffGate` | staff check | same change; it comes free with the gate crate |
| irc-gateway → ergo | ergo account JWT | SASL | already has its own key (`kube/irc/manifests/ergo-jwt-key.yaml`) |
| mc chat | chat JWT | — | already has its own key (`kilobase/mc-chat-jwt`, `kube/agones/mc/manifests/chat-jwt-external-secret.yaml`) |
| operator scripts (`reseal-supabase-jwt-keys.sh`) | anon and service JWTs | static API keys | switch to ES256 with the EC key and kid. The script stays offline, run by a human, kilobase only |
| Windmill `axum_service_token`, `automaton-key` | stored service_role JWTs | axum-kbve calls | re-mint as ES256 `svc_*` tokens, or retire them |

No other non-test path in the tree signs with the Supabase secret. The
`EncodingKey::from_secret` hits in `services/{mail,forum,wallet,rows}`,
`apps/jobboard`, `crates/{jedi,simgrid,q}` are all `#[cfg(test)]`.
`gh-webhook/index.ts:124` is a GitHub HMAC.

## 4. Edge runtime

`main/index.ts:184-190` puts `SUPABASE_SERVICE_ROLE_KEY` and `JWT_SECRET` into
`SHARED_ENV` for every worker, including `argo`, `logs`, `health` and `mc`.

`JWT_SECRET` is read through `_shared/supabase.ts:17` (`parseJwt`, used when the
token is HS256). It is also required at boot by `loadEnv` in forum, guild-vault,
irc, user-vault and vault-reader (`*/index.ts:19-25`), so those five fail to
start without it. `main` verifies before it dispatches (`index.ts:66-69`).

Target:

- `SHARED_ENV` = `SUPABASE_URL`, `SUPABASE_ANON_KEY`, `DENO_DEPLOYMENT_ID`.
- `SUPABASE_SERVICE_ROLE_KEY` goes in `FUNCTION_ENV` only for functions that call `service_*` RPCs, and later becomes a `svc_*` token per function.
- `JWT_SECRET` goes only to the five functions above while the anon key is still HS256, and to no one after step 6. Before that, `loadEnv` must stop requiring it.
- `memesh → meme` gets a dedicated bearer, the same way `MAIL_DISCORD_SECRET` is scoped.

## 5. Migration plan

Each step ships alone and is reverted by its own commit; Argo applies it. The
order puts the cheapest containment first. Rotation comes last because the anon
key in shipped bundles is the long pole.

| Step | Change | Done when / watch | Rollback |
| --- | --- | --- | --- |
| **0. Instrument** | `jedi::jwks::JwtVerifier::verify` emits a counter and a debug log with `alg`, `kid`, `role` and `iss` (one place covers every Rust verifier). `_shared/supabase.ts parseJwt` and `main` log `alg` and `role`. Add legacy client ids to `supabase-gateway-apikeys` (`anon_legacy`, `service_role_legacy`, populated in step 6) and log the matched client id in Envoy access logs, which reach ClickHouse through vector | Rows of HS256 hits by service and role in ClickHouse | revert; logging only |
| **1. Drop dead copies** | Remove `secret` (and `service-key` where it is unused) from the memes, herbmail, rentearth, irc (service-key), arpg and cryptothrone-server ESes. Delete the herbmail-game ES. Drop realtime `SUPABASE_SERVICE_ROLE_KEY` and `NEXT_PUBLIC_SUPABASE_ANON_KEY`. Check `app.settings.jwt_secret` has no reader, then drop CNPG and backup-restore-test `JWT_SECRET` (a CNPG env change restarts the instances; schedule it). Narrow the `backup-restore-test` Role to the Secrets it needs | Workloads healthy, no 401 jump (Envoy `envoy_cluster_upstream_rq{response_code="401"}`) | re-add the template key |
| **2. Split the source Secret** | Add a kilobase SealedSecret `supabase-api-keys` (anon-key, service-key) and a public `supabase-jwks` (EC public JWKS, no seal needed). Point every ES that reads only anon-key or service-key at the new Secret. Drop `supabase-jwt` from those Roles' `resourceNames` | `kubectl get role -n kilobase -o yaml`: only GoTrue, storage, realtime, postgrest and the operator can reach `supabase-jwt` | point the ES back; restore resourceNames |
| **3. Gates stop minting, then go JWKS-only** | (a) Migration: `authz.self_is_staff()` and `authz.self_is_superadmin()` granted to `authenticated`. (b) `StaffGate` calls them with the user's bearer, and `service_bearer` is deleted (`auth.rs:158-246`). (c) `config_from_env` makes `SUPABASE_JWT_SECRET` optional (`mod.rs:65-66`) and passes `None` to `JwtVerifier::new` (`mod.rs:139`) when it is unset. Its `validate_token` fallback (`proxy.rs:438`) runs only when no JWKS is set. (d) Remove `SUPABASE_JWT_SECRET` from one gate at a time, longhorn → grafana → forgejo → argocd → windmill → studio. metrics goes with them | Gate logs: no `NoKey(HS256)` denials, staff logins pass. The step-0 counter shows no HS256 for gate traffic, since staff sessions are ES256 user tokens | re-add the env (one ES line). The gate falls back to accept-both automatically |
| **4. User-token-only verifiers go JWKS-only** | Remove `SUPABASE_JWT_SECRET` from forum, wallet, jobboard, mail, rows (both trees: `kube/rows/manifests` and `kube/rows/tenants/base`), rareicon fleet and irc-gateway. Set `SUPABASE_URL` or `SUPABASE_JWKS_URI` explicitly where it now comes only from a default (jobboard). Before each one, the step-0 counter must show zero HS256 for that service. A caller with an anon-key or service-key bearer blocks the move until step 6. metrics accepts `service_role` (`auth.rs:103`), so find its callers first. axum-kbve, cryptothrone and arpg wait for their owners | Per service: 401 rate flat, HS256 counter zero | re-add the env |
| **5. Edge runtime allowlist** | As in §4: `SHARED_ENV` without secrets, per-function `SUPABASE_SERVICE_ROLE_KEY`, `JWT_SECRET` only for the five, `loadEnv` no longer requires it, a dedicated memesh→meme bearer | `deno test` in `services/functions/deno`; every function's `/health` and a smoke call; function logs show no `Auth not configured` | revert `main/index.ts` (one array) |
| **6. Re-mint the static keys as ES256** | An offline script, modelled on `reseal-supabase-jwt-keys.sh`, mints `anon` and `service_role` with the EC key and kid (keep `iss supabase`, or align it with the GoTrue issuer and fix Realtime's validator). Write them to `supabase-api-keys`. The gateway keeps the old values as `*_legacy` client ids. Rebuild and release the 7 anon-key holders listed above. Re-mint the Windmill `axum_service_token`. Retire `automaton-key` | The Envoy `anon_legacy` / `service_role_legacy` hit count reaches zero and stays there over one cache lifetime for web bundles. The CDN `/_kbve` mirror is append-only, so old bundles stay reachable and will hit `anon_legacy` until reloaded. The rn app and the Steam rareicon build need a store release, so set a deadline and accept a long tail | the legacy ids stay valid; nothing breaks |
| **7. Narrow service_role (parallel, per service)** | `svc_<service>` roles and ES256 role tokens, as in §2. Order: memes → ballot → workflows → profile → forum → wallet → mail → bbs → discordsh-bot → mc → functions. Revoke `service_role` EXECUTE per schema only after its last caller moves | PostgREST 401/403 per role; the `pg_stat_statements` role breakdown | re-grant to `service_role`, swap the env back |
| **8. Stop accepting HS256** | Give realtime a random `SECRET_KEY_BASE`, its own sealed value (this logs out realtime sessions once). Then remove the oct key from `postgrest-jwks` and `GOTRUE_JWT_KEYS`. Set storage `JWT_SECRET`/`PGRST_JWT_SECRET` and realtime `API_JWT_SECRET` to a fresh random value; realtime also needs a tenant reseed, because the tenant `jwt_secret` is stored encrypted in the DB (`seeds.exs:43`). Do this only after step 6 shows zero legacy hits | Envoy 401 rate per route (auth/rest/storage/realtime) flat for 24h; PostgREST `JWSError` and storage `invalid signature` lines in ClickHouse stay at baseline | put the oct key back in the two JWKS secrets (re-run `gen-supabase-jwt-vendor-jwks.sh` from the old value; keep it sealed offline for one week) |
| **9. Rotate** | New random `supabase-jwt.secret`; `GOTRUE_JWT_SECRET` gets it, unused once `JWT_KEYS` holds no oct key (keep it because GoTrue still loads the env). Every copy that leaked to the 16 namespaces, the edge workers and history is now worthless. Delete the `secret` property from every remaining ES and the per-namespace SecretStores that existed only for it | `grep -rn "property: secret" kube` returns only GoTrue; `kubectl get externalsecrets -A` shows no `supabase-jwt.secret` consumers | the old value stays sealed offline until step 8 has been stable for a week. Restoring it does not help once step 8 holds, so step 9's rollback is step 8's |

Later: rotate the EC key on a schedule. Add a new EC key verify-only, wait one JWKS
refresh (jedi refreshes every 300s and on an unknown kid), flip `key_ops`, then
retire the old key after the access-token TTL. Restrict `supabase-jwt-keys` to
GoTrue's own reader. `external-secrets-reader` and `backup-restore-test` can read
it today.

## Open items for owners

- **axum-kbve (kbve/kbve)**: `crates/kbve/src/authentication.rs:626-648` and `entity/session/middleware.rs:40-62` decode HS256 with the spellbook `jwt_secret`. Find out whether it still verifies Supabase tokens on that path. If it does, ES256 user sessions are already failing there. Move it to `JwtVerifier`.
- **arpg server** (`apps/arpg/server`): live, and verifies by JWKS with the secret optional. Release it, then drop its secret (row 24). cryptothrone is done (#131); herbmail-game is row 29.
- **Studio `AUTH_JWT_SECRET`**: test Studio with the env removed.
- **Realtime issuer validator**: see the caveat under "Where we start".

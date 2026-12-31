# Backend services: authn/authz audit (read-only, HEAD 1a58078c, 2026-11-12)

This review was read-only. It made no edits, ran no services and sent no production requests.

Exposure was confirmed from the `kube/` HTTPRoutes:
- kbve.com: `kube/kbve/manifests/kbve-gateway.yaml`
- all other hosts: `kube/*/manifests/httproute.yaml`

"Internet" means a path routed from `kbve-gateway`. The gateway LB `142.132.206.71` also answers directly on :80 for any Host, and no Cloudflare-only filter sits in front of it (see M1).

## Shared verification paths

| Path | Used by | Properties |
|---|---|---|
| `jedi::jwt_cache::JwtCache` (GoTrue `/auth/v1/user`) | profile, wallet, forum, bbs, ballot, memesh, mail (second step) | GoTrue refuses tokens without `sub`, so the anon and service_role keys are never accepted as a user. A token stays valid until `exp` after logout (1 h). |
| `jedi::jwks::JwtVerifier` (`crates/jedi/src/auth/jwks.rs`) | kbve-gate, `verify_service_role`, mail | The algorithm is limited to HS256 and ES256 (by kid) (`:221-239`), and `exp` is checked. `iss` is checked only when `SUPABASE_JWT_ISSUER` is set, which it is not in kube. `aud` is never checked (`:110`). Callers must therefore require `sub` and `role`. Every caller in scope does, through its `Claims.sub: String` or a role check. |
| `jedi::request::extract_request_token` | wallet, forum, profile | Accepts the `sb-access-token` cookie. Nothing in the repo sets that cookie today, so this is latent (L-CSRF). |
| Own verifiers | chat (aud pinned), rareicon (aud + UUID sub), rows (UUID sub), jobboard (UUID sub), q/simgrid (HS256 + sub + username), metrics (`gate::Claims` + role=authenticated on ingest) | No algorithm confusion was found. |

## Per-service table

| Service | Auth model | Internet? | Findings |
|---|---|---|---|
| kbve-gate (`crates/kbve/src/gate`); fronts argo, grafana, longhorn, windmill, forgejo UI, studio | JWT (HS256+JWKS) with required `sub`, then the `is_staff`/`is_superadmin` RPC (30 s cache). Token from bearer, `kbve_gate` cookie (HttpOnly, Secure, Lax, `.kbve.com`) or `?access_token=`. Strips identity headers and gate cookies (79b17de4 re-verified, `proxy.rs:576-627`). | yes | **M3** no Origin check on unsafe methods or WS upgrades while injecting a privileged upstream bearer (`proxy.rs:650-680`, `:789-837`). **L** `?access_token=` lands as a session cookie for any valid token, i.e. login CSRF / session fixation (`proxy.rs:517-521`, `:280-296`). |
| Grafana (behind grafana-gate) | `auth.proxy` on the `X-WEBAUTH-USER` header, `auto_sign_up`, anonymous Viewer (`kube/monitoring/manifests/values.yaml:22-37`) | via gate only | **H2** the Grafana pod has no ingress policy, so any in-cluster pod can send `X-WEBAUTH-USER` itself and act as any Grafana user, including the admin. That also bypasses the Prometheus/Alertmanager CNPs, which admit grafana pods, and the firecracker NP, which admits the whole monitoring namespace (`firecracker-networkpolicy.yaml:35-41`). Studio (`studio-network-policy.yaml`) and Longhorn (`longhorn-network-policy.yaml`) show the right pattern. |
| kbve-service (axum-kbve, `ghcr.io/kbve/kbve:1.0.296`) | Unknown: **source is not in the repo** and the image cannot be rebuilt (ghcr 403, `kbve-deployment.yaml:44-46`) | yes: `/ws`, `/fc/`, `/dashboard/*` proxies, VNC, guac | **H1** the internet-facing binary cannot be audited or patched. Its SA `kbve-app` holds the ClusterRole `kbve-kubevirt-manager` with `patch/update` on **all Deployments cluster-wide** (`kube/kbve/manifests/kubevirt-rbac.yaml`), which amounts to cluster-admin through pod-template edits. It is also the only public path to firecracker-ctl (see M7). |
| profile | JwtCache; CORS permissive, no credentials | yes | none above info. Public Discord role/boost data is intentional (`http.rs:146-200`). |
| osrs | none; read-only, two constant upstream URLs | yes | none |
| wallet | JwtCache. Staff via `forum.is_staff`. Money paths are single SQL RPCs with an idempotency key. Stripe HMAC check is constant-time with a 300 s tolerance. | yes | **H3** referral clicks mint credits unauthenticated, deduped only on the exact `ip_hash` (`schemas/sql/schema/referral/referral_rpcs.sql:194-203`; `subnet_hash` is stored but never read; `services/wallet/src/referral.rs:265-266`). There is no per-referrer daily cap, and the bot filter is a UA substring match (`referral.rs:243`). An IPv6 /64, multiplied by enabled target slugs, yields credits worth roughly $0.10 per click. **M4** the Stripe top-up credits on `checkout.session.completed` without checking `payment_status` (`services/wallet/src/topup.rs:211-262`). **L** no-body POSTs `me_disable_target`/`me_set_default` accept cookie auth (`referral.rs:430,456`). **L** no rate limit on `topup::checkout`. **Info** `/api/v1/*/service/*` is internet-reachable behind the service_role JWT only. |
| forum | JwtCache. RPCs re-check author/staff. PostgREST filters validated (`visibility.rs:29-61`). | yes | **M5** the markdown image allowlist passes protocol-relative `//host/x` (`crates/kbve/src/markdown/mod.rs:235`, ammonia `UrlRelative::PassThrough` at `:205`). This leaks viewer IP/UA and enables same-origin GET embeds such as `/referral/<h>`, which compounds H3. **L** no per-user write rate limit (`services/forum/src/http.rs:716-800`). |
| bbs (HTTP claim plus SSH/PETSCII LB) | JwtCache; device-code claim (32^8, 300 s TTL, 512 live) | yes | **L/M** a redeemed device code persists the terminal's SSH key, confirmed only at the terminal (`services/bbs/src/bbs/session.rs:928-990`), which makes device-code phishing persistent. **L** the claim rate limit fails open when Valkey is down (`api.rs:103-114`). |
| chat / irc-gateway | Own JWT verifier (aud=authenticated, sub, exp, iat). CORS credentials only for `*.kbve.com`. CRLF fix c458c394 re-verified (`ergo::irc_safe`). | yes (chat.kbve.com) | **H4** IRC account takeover. `Claims::irc_nick` falls back to user-writable `user_metadata.preferred_username/user_name/nickname` when `kbve_username` is absent (`services/chat/src/auth/jwt.rs:44-57`). The gateway then mints an ergo SASL token for that name (`gateway/websocket.rs:62-99`), and ergo runs with `force-nick-equals-account` and always-on clients. Separately, nicks are cut to 16 characters (`jwt.rs:11,68-79`) while usernames allow 63, so prefixes collide. Same pattern in `minechat.rs:94-96,160`. |
| ballot | JwtCache. SQL `is_moderator` / owner checks. Webhook SSRF guard is good (`hook.rs:115-196`). | yes (discord.sh/api/v1/ballot) | **M1** trusts `cf-connecting-ip` (`services/ballot/src/limit.rs:79-92`), but the origin is reachable without Cloudflare. Vote caps in SQL still hold. |
| metrics | Ingest anonymous. Staff reads via `gate::Claims` + staff. Constant-time tokens. | yes | **M2** unauthenticated ClickHouse writes. `METRICS_INGEST_TOKEN`/`METRICS_AUTH_PROJECTS` are unset in `kube/metrics/manifests/metrics-deployment.yaml`. The per-project budget is keyed on the caller's `project` string (`state.rs:159-162`), and `user_id` in the body is trusted. The output feeds the GitLab triage issues (`triage.rs`). **M1** spoofable client IP (`rest/ingest.rs:30-52`). **L** staff ClickHouse SQL is built with `format!` + `quote` (`rest/groups.rs:27-28`). |
| mail | JwtVerifier + GoTrue; `rpc_as_user`. Recipient gate, daily cap and 10/min in SQL. Header scrub. CORS allowlist. | yes (`/mail` on herbmail, meme.sh, rareicon) | none above low. **L** `jwt_cache.rs:213-218` prefers `user_metadata` over the claim for `kbve_username` (display only today). |
| kbve-cdn | Name/path validated (`[A-Za-z0-9._-]`, no `..`). Fixed origin, 32 MiB cap. | yes | none |
| jobboard | Own verifier (UUID sub). Parameterised SQL. Staff from `staff.members`. | yes | **L** open relay proxy with permissive CORS that forwards client headers and Set-Cookie (`apps/jobboard/server/src/rest/proxy.rs`). |
| memesh | JwtCache | yes | **L** view/share counters have no dedup or rate limit (`apps/memesh/server/src/api.rs`). |
| herbmail, kbve-web, discordsh-web, rareicon-web | Static ServeDir; escaped SSR | yes | none |
| rows (OWS) | Supabase JWT with UUID sub. Service key is argon2. Public allowlist in `routing.yaml`. Authz fixes 75c47ec6 / 17f0a61c / e5e35620 re-verified. | partly (allowlist) | **H5** pre-registration account takeover. Public `RegisterUser` (no email verification) creates a row, and on the victim's first `ExternalLoginAndCreateSession` the row matching the email claim is re-keyed onto the victim's UUID, **moving the attacker's sessions too** and keeping the attacker's password (`services/rows/src/repo/users.rs:346-375`; login fallback `:61-95`). **M6** an argon2 verify on any caller-supplied service key, plus unthrottled `RegisterUser` hashing, is a CPU/memory DoS (`supabase.rs:146-153`, `service/auth.rs:176-182`, `ws.rs:166-193`, `grpc.rs:68-79`). **L** legacy login is not tenant-scoped (`repo/users.rs:18-24,61-66`). **L** no character cap. |
| firecracker-ctl | **none** in the service. NetworkPolicy admits only `kilobase/functions`, `kbve/kbve` and the monitoring namespace. Billing identity comes from the `x-kbve-account-id` header (`billing_wallet.rs:27-34`). Traversal fix a02ab3a2 re-verified (`main.rs:779`, `:539`). | indirect via kbve-service `/fc/`, `/dashboard/firecracker*` | **M7** with no auth in the service, it depends on unauditable axum-kbve (H1) and on the Grafana hole (H2) through the monitoring-namespace NP rule. **L** unvalidated `boot_args` (`main.rs:2584-2591`), no vcpu/mem clamp, `/fc/deploy` skips `vm_slots`. |
| rareicon server | `/token`: Supabase JWT (aud + UUID sub) leads to a 60 s netcode connect token. CORS from env. | yes (wss.rareicon.com) | **M8** the WS accepts 64 MiB messages / 16 MiB frames before the handshake, into an unbounded mpsc (`apps/rareicon/server/src/listen.rs:199-201`, tungstenite defaults). **L** `/token` unthrottled (`door.rs:265-334`). **L** guest keys use FNV/murmur rather than an HMAC (`identity.rs:180-193`; server-side only today). |
| functions (deno, api.kbve.com/functions/v1) | Gateway `parseJwt` with no role/sub check (`functions/main/index.ts:63-77`); handlers mostly use the user client (RLS) | yes | **L/M** `forum/threads.ts:86-101` `thread.get` uses service-role with only `neq(status,removed)`, so it serves draft/scheduled/pending threads that RLS hides, and the anon key passes. **L** `requireUserToken` accepts the anon key (`_shared/supabase.ts:129-137`). |
| kilobase (pgrx ext) | n/a | via PostgREST? | **Needs one live check**: refresh-job tables and functions may sit in `public` with default grants (`schemas/sql/dbmate/init/05-cluster-bootstrap.sql:25`; only `kilobase_try_refresh` is revoked, `services/kilobase/src/sql.rs:111`). Run `SELECT has_table_privilege('anon','public.matview_refresh_jobs','INSERT')`. If it returns true, anon can queue refreshes (DoS). |
| kubectl, graph, gate binary | CLI / nginx static / sidecar | graph: yes (static) | none |
| supabase-gateway CORS | `allowCredentials: true` with `http://localhost:*` origins in prod (`kube/supabase-gateway/manifests/policies.yaml`) | yes | **L** |

Things outside the read: the SQL bodies of the market/store RPCs, which were assumed to enforce ownership and atomicity as their comments say; the production askama templates; and the axum-kbve source.

## Findings by severity

- **High**
  - H1: axum-kbve is unauditable and holds cluster-wide deployment patch rights.
  - H2: the Grafana auth-proxy header can be spoofed in-cluster.
  - H3: referral credit minting.
  - H4: IRC account takeover.
  - H5: rows pre-registration takeover.
- **Medium**
  - M1: the client-IP header can be spoofed from the origin.
  - M2: metrics ingest has no auth or allowlist.
  - M3: the gate has no Origin check.
  - M4: Stripe `payment_status`.
  - M5: forum protocol-relative images.
  - M6: rows argon2 DoS.
  - M7: firecracker-ctl has no auth.
  - M8: rareicon WS message size.
- **Low/Medium**
  - The BBS key is persisted on claim.
  - Forum drafts are served via the edge function.
  - Kilobase grants (pending the live check).
- **Low**: listed per service above.

## Fix proposals (one MR each, with the proving test)

1. **H5 rows re-key** (`services/rows`)
   - Fix:
     - Drop `RegisterUser` and `LoginAndCreateSession` from `kube/rows/tenants/base/routing.yaml`, or put them behind `require_service_key`.
     - In `find_or_create_supabase_user`, on an email match with a different guid, delete that guid's `usersessions` instead of moving them, and set `passwordhash` to random.
   - Test: an sqlx integration test.
     1. `register(E,pw)` then `login`, which gives session S.
     2. `external_login(sub=U,email=E)`.
     3. Assert `resolve_session(S)` fails, `login(E,pw)` fails, and the characters are owned by U.
2. **H4 chat nick** (`services/chat`)
   - Fix:
     - `irc_nick` returns only `kbve_username`.
     - With no username, refuse the upgrade or use `g-<sub8>` without SASL.
     - Refuse names longer than ergo `nicklen` (32) rather than truncating.
     - Apply the same change to `minechat.rs`.
   - Test:
     - With `kbve_username=None` and `preferred_username="alice"`, there is no "alice" nick and `sasl::token` is not called.
     - Two 17-character usernames sharing a prefix do not map to one nick.
     - Replace the existing fallback tests.
3. **H3 referral** (`schemas/sql/schema/referral`, `services/wallet`)
   - Fix:
     - Dedup on `subnet_hash`.
     - Add `reward_policy.max_credited_per_referrer_per_day`, checked under the existing advisory lock.
     - Record a click only when `Sec-Fetch-Mode: navigate`.
   - Test:
     - dbmate migration test: two `ip_hash`es with the same subnet credit once, and N+1 subnets credit N.
     - Rust unit test: a non-navigate request redirects without calling `record_click`.
4. **H2 Grafana** (`kube/monitoring`)
   - Fix: a CiliumNetworkPolicy on `app.kubernetes.io/name: grafana` that admits only `grafana-gate` pods (and `host`). Also narrow the firecracker NP's monitoring rule to `app.kubernetes.io/name: prometheus`.
   - Test: a policy test in CI that renders the manifests and asserts every Deployment or StatefulSet with `auth.proxy` (or a known unauthenticated UI) has a matching ingress CNP. Live check: `kubectl run` a curl pod in `default` and get a timeout against `monitoring-grafana:80`.
5. **H1 axum-kbve** (`kube/kbve`)
   - Fix:
     - Replace the ClusterRole with a namespaced Role covering only the VM namespaces and only the named deployments it scales (`resourceNames`).
     - Track bringing axum-kbve source in-repo, or retiring its `/dashboard/*` proxies in favour of kbve-gate instances.
   - Test: `kubectl auth can-i patch deployments -n kube-system --as=system:serviceaccount:kbve:kbve-app` returns `no`, asserted in a manifest test that greps the RBAC for `deployments` without `resourceNames`.
6. **M1 client IP** (`kube/kbve` + `services/ballot`, `services/metrics`)
   - Fix:
     - Restrict the LB ingress to Cloudflare CIDRs (keeping a separate listener for grey-cloud hosts), or strip `cf-connecting-ip` at the gateway for non-CF peers.
     - In code, trust CF only behind a `TRUST_CF_HEADER` flag and otherwise use the rightmost XFF entry.
   - Test: unit tests that, with the flag off, `client_ip` ignores `cf-connecting-ip` (ballot `limit.rs`, metrics `ingest.rs`).
7. **M2 metrics ingest** (`services/metrics`)
   - Fix:
     - `METRICS_PROJECTS` allowlist, applied in `into_row`.
     - Null `user_id` for anonymous callers.
     - Set `METRICS_AUTH_PROJECTS=rareicon` (rollout owed).
     - Count the global cap in events.
   - Test:
     - `project:"random-xyz"` gives 202 with `dropped==n` and nothing queued.
     - An anonymous `user_id` reaches the queue as null.
8. **M3 gate Origin** (`crates/kbve/src/gate/proxy.rs`)
   - Fix: for non-GET/HEAD/OPTIONS requests and WS upgrades authenticated by cookie (not bearer), require `Origin` to equal the external base origin (or `Sec-Fetch-Site: same-origin`). Otherwise return 403.
   - Test: an axum oneshot test where a POST with the `kbve_gate` cookie and `Origin: https://evil.kbve.com` gets 403, the same request with the matching Origin is forwarded, and a bearer-header POST is unaffected.
9. **M4 Stripe** (`services/wallet/src/topup.rs`)
   - Fix:
     - Credit only when `payment_status=="paid"`.
     - Also handle `checkout.session.async_payment_succeeded`.
     - Optionally pin `payment_method_types[]=card`.
   - Test: a signed `completed` with `unpaid` returns 200 without calling `store_apply_topup`; `async_payment_succeeded` credits once.
10. **M5 markdown** (`crates/kbve/src/markdown/mod.rs`)
    - Fix: `is_image_host_allowed` rejects a `//` or `\` prefix, and anything that resolves off-host when joined to a dummy base.
    - Test: rendering `![x](//evil.example/x.gif)` and `/\evil.example` with an empty allowlist contains no `evil.example`.
11. **M6 rows service key** (`services/rows/src/supabase.rs`)
    - Fix:
      - Compare the SHA-256 of the key in constant time (`subtle`).
      - Throttle `RegisterUser` with `login_throttle`.
    - Test: `validate_service_key` accepts the right key and rejects a wrong one, and 1000 wrong verifies take under 50 ms.
12. **M7 firecracker-ctl** (`services/firecracker`)
    - Fix: a required shared bearer (ESO secret), checked in constant time on everything except `/health` and `/metrics`. Honour `x-kbve-account-id` only with that bearer. Clamp vcpu/mem and validate `boot_args`.
    - Test: an axum oneshot test where `/vm/create` gets 401 without the bearer and 201 with it (mock binary), and `/health` gets 200 without it.
13. **M8 rareicon WS** (`apps/rareicon/server/src/listen.rs`)
    - Fix: `.with_socket_config(WebSocketConfig{max_message_size:Some(64<<10),max_frame_size:Some(64<<10),..})`.
    - Test: an integration test where a 1 MiB binary message closes the socket and a normal handshake still connects.
14. **Forum edge function** (`services/functions/deno/functions/forum/threads.ts`)
    - Fix: `.in("status",[active,archived,locked,sold,expired])` plus an active-space join, or use the user client. Have `parseJwt` require `role==="authenticated"` and a `sub`.
    - Test: a Deno test where a draft slug requested with the anon token returns 404.
15. **BBS claim** (`services/bbs`)
    - Fix: persist the SSH key only when the web claim body carries `remember_key:true`, shown next to the fingerprint. Make the claim limiter fail closed (`bbs::limit::Limiter`).
    - Test: a claim without `remember_key` never calls `set_ssh_keys` (fake upstream).

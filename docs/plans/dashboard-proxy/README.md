---
audited: 2026-11-26
status: partial
issues: [34, 55]
---

# dashboard-proxy — the dashboard's proxies, out of axum-kbve

Tracked in [#34](https://gitlab.com/kbve/workspace/-/work_items/34) and [#55](https://gitlab.com/kbve/workspace/-/work_items/55).

Build plan for GitLab #34. Paths are repo-relative, at `d49d3d79`.

## Why

Every `/dashboard/<svc>/proxy` route on kbve.com is served by axum-kbve
(`kube/kbve/manifests/kbve-deployment.yaml`), whose image
`registry.gitlab.com/kbve/workspace/kbve:1.0.296` is a copy of an image that
cannot be rebuilt from this repo. It also holds the Postgres superuser URL, the
JWT signing secret, the service_role key and the ArgoCD admin token, and it
accepts the session from a `.kbve.com` cookie or `?access_token=`.

`services/dashboard-proxy` takes over the `/proxy` routes only, holding only
what each route forwards. The source it ports is `apps/kbve/axum-kbve/src/
transport/proxy/` in the old GitHub repo (KBVE/kbve).

## Auth, every route

1. `Authorization: Bearer <supabase access token>` is the only credential
   read. The `sb-access-token`, `kasm_session` and `dashboard_session` cookies
   and `?access_token=` are ignored: a cookie on `.kbve.com` is sent by every
   sibling subdomain, so a bodiless POST from one of them would be
   authenticated.
2. The signature is checked locally against GoTrue's JWKS (ES256, `jedi::jwks`).
   No HS256 secret is configured, so the signing secret is not in this pod.
   Missing, malformed, wrongly signed or expired: **401**.
3. `jedi::jwt_cache::JwtCache` confirms the session with GoTrue
   (`/auth/v1/user`) and reads the staff bitmask (`rpc/staff_permissions`),
   with the anon key. Revoked session: **401**.
4. Each request needs **DASHBOARD_VIEW** or **DASHBOARD_MANAGE** (table below).
   Missing it: **403**. SUPERADMIN satisfies both.

Before forwarding, the request loses `cookie`, `authorization`, `apikey`,
`x-customerguid`, `forwarded`, `x-forwarded-*`, `x-real-ip`, `x-webauth-user`,
every `x-kbve-*`, the hop-by-hop headers and the `access_token` query
parameter. The proxy then sets only what the upstream needs. `x-kbve-account-id`
is never taken from the client; for firecracker-net it is set from the caller's
own wallet account. Responses lose `set-cookie` and the hop-by-hop headers and
gain `content-security-policy: sandbox` and `x-content-type-options: nosniff`,
so nothing an upstream (or a firecracker guest) returns can set a kbve.com
cookie or run as kbve.com.

Paths containing `..`, `//`, `\` or an encoded `.`, `/` or `\` are refused
(400) before any rule is applied, so a rule that reads the path cannot be
walked around.

## Routes

"Read" is GET, HEAD or OPTIONS. Everything else is a write unless the row says
otherwise.

| Path | Upstream | Credential sent | Needs |
| --- | --- | --- | --- |
| `/dashboard/workflows/proxy/*` | `windmill-gate.windmill:5678` | the caller's own bearer; the gate's SSO bridge acts as that user | VIEW for the reads kbve-web makes under `api/w/kbve/` (`scripts/list`, `scripts/get/`, `flows/list`, `flows/get/`, `jobs/list`, `jobs/completed/list`, `jobs/queue/list`, `jobs_u/completed/get_result_maybe/`, `jobs_u/completed/get/`, `jobs_u/get/`, `jobs_u/getupdate/`, `jobs_u/get_logs/`) and for running `f/web/*` (`jobs/run{,_wait_result}/{p,f}/f/web/...`, except `f/web/staff/*`); **everything else MANAGE** |
| `/dashboard/edge/proxy/*` | `kong.kilobase:8000/functions/v1` | the caller's bearer + the anon `apikey` (edge `main` verifies it by JWKS) | VIEW read, MANAGE write |
| `/dashboard/firecracker/proxy/*` | `firecracker-ctl.firecracker:9001` | none | VIEW read, MANAGE write |
| `/dashboard/firecracker-net/proxy/*` | `firecracker-ctl-net.firecracker:9001` | none; `x-kbve-account-id` = the caller's wallet account | MANAGE |
| `/dashboard/argo/proxy/*` | `argocd-server.argocd:443` (internal CA) | `kbve-dashboard` account token (get + sync only) | VIEW read, MANAGE write |
| `/dashboard/grafana/proxy/*` | `monitoring-grafana.monitoring:80` | none (anonymous viewer) | VIEW read and Prometheus query POSTs (`api/ds/query`, `api/datasources/proxy/uid/<uid>/api/v1/query{,_range}`), MANAGE other writes |
| `/dashboard/clickhouse/v1/<read>` | ClickHouse HTTP, fixed query templates from `jedi::pipe_clickhouse` and `advisor` in `reads.rs`, answered as `kbve.clickhouse.v1` | `kbve_dashboard_reader` (SELECT on `observability`, `gameops`, `advisor`) | VIEW or an `ops:read` key (POST only; the body is the read's request message, never SQL) |
| `/dashboard/forgejo/proxy/*` | `forgejo-http.forgejo:3000` | `read:repository` token (`forgejo-dashboard-read-token`) | VIEW read; writes 405 |
| `/dashboard/cube/proxy/*` | `cube.cube:4000/cubejs-api/v1` | Cube API JWT | VIEW read and `load`, MANAGE other writes |
| `/dashboard/vm/proxy/*` | `kubernetes.default.svc` | the pod's own service account token (`dashboard-proxy`) | only `apis/kubevirt.io/v1/…`, `apis/subresources.kubevirt.io/v1/…` and `apis/apps/v1/namespaces/kasm/deployments…`; anything else 404. VIEW read, MANAGE write |
| `/dashboard/chuckrpg/proxy/<tenant>/*` | the tenant's ROWS from `CHUCKRPG_TENANTS` | the tenant's `x-customerguid` | VIEW read, MANAGE write |
| `/dashboard/chuckrpg/proxy/<tenant>/api-docs/openapi.json` | the tenant's `docs` port, this one path only | none | VIEW |

Stricter than axum-kbve, on purpose: there every one of these but argo,
forgejo, cube and firecracker-net let DASHBOARD_VIEW write (VM start/stop,
firecracker `vm/create`, edge invokes). Windmill no longer refuses runs outside
`f/web/*` outright; it asks MANAGE for them.

Vibeshine (`/dashboard/vibeshine/proxy/*`, `/api/v1/vibeshine/status` and
`/api/v1/vibeshine/webrtc/*`) goes to the gmktec at `https://10.10.0.5:47990`
over wg0, set by `VIBESHINE_UPSTREAM_URL`. It sends `api-token` from
`vibeshine-config`, and `webrtc-token` for the WebRTC calls.

### Not ported

| Route | Why |
| --- | --- |
| `/dashboard/kasm/*`, `/dashboard/guac/proxy`, `/dashboard/vm/vnc*`, `/dashboard/tickets` | iframe, new-tab and WebSocket viewers, which carry no header. Served by `services/desktop-proxy` (`docs/project/desktop-proxy.mdx`) on one-use, path-bound tickets (#55). |
| `/dashboard/firecracker/{deployments,stats}`, `/api/v1/fc/*`, `/fc/*`, `/dashboard/chuckrpg/tenants` | not `/proxy` routes; deployments/stats read the wallet database directly |
| `/dashboard/factorio/proxy`, `/dashboard/storage/proxy` | no kbve-web caller; storage already goes through longhorn-gate |
| `/dashboard/reel/*` | not routed by the gateway |

## Secrets held

| Secret (namespace kbve) | Keys the pod reads | From |
| --- | --- | --- |
| `dashboard-proxy-supabase` (new ExternalSecret) | `anon-key` | kilobase `supabase-jwt` |
| `dashboard-proxy-argocd` (new ExternalSecret) | `token` (`kbve-dashboard`) | argocd `argocd-gate-dashboard-token` |
| `dashboard-proxy-forgejo` (new ExternalSecret) | `api-token` | forgejo `forgejo-dashboard-read-token` |
| `dashboard-proxy-clickhouse` (new ExternalSecret) | `endpoint`, `username`, `password` | clickhouse `clickhouse-dashboard-reader-credentials` |
| `dashboard-proxy-chuckrpg` (new ExternalSecret) | `customer-guid` | rows-chuckrpg-beta `rows-customer-guid` |
| `cube-credentials` (existing SealedSecret) | `api-token` | as is |
| `kbve-internal-ca-tls` | `ca.crt` only | as is |
| service account `dashboard-proxy` | a projected token, 10-minute expiry, apiserver audience; `automountServiceAccountToken: false` | read-only VMs cluster-wide, start/stop/restart in `angelscript`, list deployments in `kasm` |

Not held, unlike axum-kbve: `SUPABASE_JWT_SECRET`, `SUPABASE_SERVICE_ROLE_KEY`,
any Postgres URL, the ArgoCD admin token, Windmill's superadmin token, Valkey,
S3, Twitch, Discord, RCON.

### Forgejo token

The only kbve-web caller of `/dashboard/forgejo/proxy` is the home page's repo
list (`homeService.ts`: `GET api/v1/repos/search`). The Forgejo admin UI
(`forgejoService.ts`) writes through `/dashboard/forgejo/api/*`, a typed axum
surface that is not a `/proxy` route and stays on axum-kbve. So the route is
read-only: every non-read method is 405, and it forwards a token scoped
`read:repository`, which is what `repos/search` needs and nothing more.

The `forgejo-deploy-keys` `api-token` it used before is a SealedSecret made by
hand; its scopes are not recorded in git, and ARC runners and axum-kbve read the
same secret. `kube/forgejo/manifests/dashboard-read-token.yaml` mints the new
one instead: a PostSync hook, if `forgejo-dashboard-read-token` does not exist,
asks `POST /api/v1/users/<admin>/tokens` (basic auth from `forgejo-admin`) for
`scopes: ["read:repository"]` and stores `token` and its `name`. It is the
admin's token so private repos still list; a dedicated non-admin user would
show only what it is a collaborator on.


### Advisor

`POST /dashboard/clickhouse/v1/advisor` (body `{}`, a `kbve.clickhouse.v1`
`AdvisorRequest`) reads `advisor.lints`, which the kilobase `supabase-advisor`
CronJob fills every six hours. It runs three fixed queries from
`schemas/sql/advisor/README.md` and answers an `AdvisorResponse`: the last two
run times, the latest run by level and category, and the lints that appeared
or cleared between the two. The MCP's `db_advisor` tool reads it.

### Service account token

Only the vm route (`kubernetes.default.svc`, which carries the kubevirt calls
for every namespace and the kasm deployment list) reads the pod's token, as
`Cred::TokenFile`, re-read on every request. Argo uses its own bearer. So the
default mount is off and the deployment projects a 600-second token (the
shortest the apiserver issues; the kubelet rotates it at 80%) plus
`kube-root-ca.crt` at the path the code reads. The audience is left to the
apiserver's own, the only one it accepts. A leaked token is good for ten
minutes, not the year the kubelet stretches a default mount to.

### ClickHouse reader

The route reads as `kbve_dashboard_reader`, not `kbve_ingest` (which holds
`ALL` on six databases). `kube/clickhouse/manifests/dashboard-reader.yaml`
holds all of it:

- ESO's password generator makes the password once in `clickhouse`
  (`clickhouse-dashboard-reader-credentials`: `endpoint`, `username`,
  `password`); kbve reads it through `clickhouse-remote-secret-store` as
  `kbve-external-secrets`, allowed that one secret by a Role beside it.
- The `ch-dashboard-reader` PostSync hook, as admin, creates the user
  (`sha256_password`, pod network only), resets its password and hosts, revokes
  everything and grants back exactly `SELECT` on `observability.*` (logs and
  alerts), `gameops.*` (factorio) and `advisor.*`. Rerunning it converges.

The query templates still inline escaped strings: jedi's `execute_select` takes
SQL only. ClickHouse's HTTP interface does take bound parameters
(`{name:String}` with `param_name=` on the URL, despite the note in jedi's
`logs.rs`), so moving jedi to them is open; until then
`reads::tests::hostile_strings_stay_inside_their_literal` checks every
string a caller can set (namespace, pod, service, level, search, factorio
server) against quotes, backslashes, `''`, comments, `UNION`, `FORMAT` and
`{x:String}`: the SQL shape must not change and the input must read back whole.
With a SELECT-only user an escaping bug is a read of those three databases, not
a write.

## Network policy

- `kube/firecracker/manifests/firecracker-networkpolicy.yaml`: admit
  `kbve/app=dashboard-proxy` on 9001 to `firecracker-ctl`, `firecracker-ctl-net`
  and `firecracker-ctl-direct` (the `firecracker-ctl-net` Service selects the
  direct pods).
- `kube/monitoring/manifests/monitoring-network-policy.yaml`: admit
  `kbve/app=dashboard-proxy` to Grafana on 3000.
- Supabase is reached through kong, as kbve-wallet does; functions and
  PostgREST admit only the gateway.

## Cutover

1. This change: the project, image build, Deployment, Service, ExternalSecrets,
   RBAC and policies. Nothing routes to it.
2. After `registry.gitlab.com/kbve/workspace/dashboard-proxy:<version>` is
   pullable and the pod is Ready: one gateway change adding a rule to
   `kbve-routes` that sends the `/proxy` prefixes above to
   `dashboard-proxy-service:8080`. Gateway API prefers the longer prefix, so
   `/dashboard/firecracker/proxy` wins over the broader `/dashboard/firecracker`
   rule that stays on kbve-service.
3. After a week clean: drop `ARGOCD_*`, `CUBE_*`, `GRAFANA_*` and the
   `app: kbve` rules in the firecracker and Grafana policies from axum-kbve.
   `FORGEJO_*` stays while axum-kbve serves `/dashboard/forgejo/api/*`.

## Checks

- Permission matrix per route: no token, VIEW, MANAGE, wrong signature, expired.
- Windmill: `f/web/*` runs with VIEW, `f/web/staff/*` and others need MANAGE,
  a GET that runs (`run_wait_result`) is still a run.
- Forwarded headers: cookie, authorization, `x-kbve-*` stripped; a cookie or
  `?access_token=` alone is 401; `x-kbve-account-id` is the caller's account
  even when the client sends another.
- `cargo test -p dashboard-proxy`, `cargo clippy -p dashboard-proxy
  --all-targets -- -D warnings`, rustfmt.

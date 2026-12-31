# kbve edge audit — 2026-11-12 (read-only)

Sources: `kubectl get gateways,httproutes,{grpc,tls,tcp,udp}routes,ingresses,services,pods,securitypolicies,backendtrafficpolicies,clienttrafficpolicies,envoyproxies -A -o json`, `cilium-config`, repo `kube/`, and one benign GET/HEAD or TCP connect per endpoint. No Secret data read. Raw JSON is in `audit/raw/`.

Addresses: LB VIP **142.132.206.71** (Cilium LB-IPAM, shared `public-71`), node IP **142.132.206.74** (Talos, `enp195s0`, host firewall off).
No Ingress objects and no GRPC/TLS/TCP/UDPRoutes exist.

**Gateways**
- `kbve/kbve-gateway`: **Cilium** GatewayClass, *not* Envoy Gateway. This matters because no Envoy Gateway policy (ClientTrafficPolicy, BackendTrafficPolicy, SecurityPolicy) can attach to it. It has an `:80` listener plus `:443` listeners for `*.kbve.com`, `kbve.com`, `direct.git.kbve.com`, `meme.sh`, `rareicon.com`, `api.`, `wss.`, `metrics.rareicon.com`, `cryptothrone.com`, `game.`, `chuckrpg.com`, `api-beta.chuckrpg.com`, `cityvote.com`, `discord.sh`, `rentearth.com`, `www.`, `herbmail.com` and `www.`. Every route attaches without a `sectionName`, so every route is also served in plaintext on :80.
- `headscale/headscale-edge`: Envoy Gateway, :8443 on the shared VIP.
- `kilobase/supabase-gateway`: Envoy Gateway, ClusterIP :8000. It is reached only through `api.kbve.com` / `supabase.kbve.com` on the Cilium gateway.

## 1. HTTP inventory

Gate column:
- **KG** means kbve-gate 0.1.12. It checks a Supabase JWT plus `is_staff`; studio uses `authz.is_superadmin`.
- **AK** means an Envoy `apiKeyAuth` SecurityPolicy.

DNS column: **CF** means proxied by Cloudflare; **origin** means the name resolves straight to the origin. Every CF host was also confirmed reachable directly at .71 via `--resolve`. Origin bypass is confirmed (already known).

| Host | Path | Backend | Gate | Backend auth | DNS | Exposure |
|---|---|---|---|---|---|---|
| argo.kbve.com | / | argocd-gate→argocd-server | KG staff (401 probed) | Argo token injected by gate | CF | OK |
| grafana.kbve.com | / | grafana-gate→grafana | KG staff (401) | Grafana `auth.proxy` with no whitelist (see F4) | CF | OK at edge |
| longhorn.kbve.com | / | longhorn-gate→longhorn-frontend | KG staff | **none** (Longhorn has no auth) | CF | OK at edge, gate is the only control |
| kbve.com | /dashboard/storage/proxy/{volumes,nodes} | longhorn-gate | KG (401) | none | CF | OK |
| windmill.kbve.com | / | windmill-gate | KG (401) | Windmill (superadmin token injected) | CF | OK |
| supabase.kbve.com, api.kbve.com | / (catch-all, incl. /pg, studio) | supabase-gateway→studio-gate→studio | KG `is_superadmin` (401 on /pg/tables) | studio none, pg-meta behind it | CF | OK, critical if the gate fails |
| api.kbve.com | /rest/v1, /graphql/v1 | PostgREST | AK (401) | JWT/RLS | CF | OK |
| api.kbve.com | /rest/v1 exact (OpenAPI root) | PostgREST | AK admin keys | — | CF | OK |
| api.kbve.com | /auth/v1/* | GoTrue | AK | GoTrue | CF | OK |
| api.kbve.com | /auth/v1/{verify,callback,authorize,.well-known,oauth} | GoTrue | none (by design) | GoTrue | CF | OK |
| api.kbve.com | /storage/v1/* | storage | AK | JWT | CF | OK |
| api.kbve.com | /storage/v1/object/{public,sign,info/public}, render, upload/sign, upload/resumable, **s3** | storage | **none** | storage (S3 = SigV4, resumable = JWT) | CF | Low |
| api.kbve.com | /functions/v1/* | edge functions | **none** | per-function (401 probed) | CF | Low, depends on each function |
| api.kbve.com | /realtime/v1 | realtime | AK | JWT | CF | OK |
| forgejo/git.kbve.com, **direct.git.kbve.com** | /api/, /v2/, /-/, /KBVE/, /user/login, /user/oauth2/ | forgejo-http directly | **none** | Forgejo (password login on, REQUIRE_SIGNIN_VIEW) | CF; direct.git = origin | Medium (password spray with no WAF) |
| same | / (everything else) | forgejo-gate | KG | Forgejo | — | OK |
| mc.kbve.com | /api/, /v2/, /-/, /KBVE/ → Forgejo; / → 301 kbve.com/mc | forgejo-http | none | Forgejo | origin **.74** (no 443 there) | Info, stale |
| kbve.com | ~30 `/dashboard/*` + `/fc` (/dashboard/{argo,grafana,clickhouse,cube,vm,edge,guac,kasm,firecracker,…}/proxy) | **legacy ghcr.io/kbve/kbve:1.0.296** (kbve-service:4321) | none at edge | app JWT + `DASHBOARD_VIEW` (proxies 401 without a token; `access_token` accepted in the query string) | CF | **High** blast radius (F3) |
| kbve.com | /ws, /dashboard/vm/vnc, /dashboard/guac/…/websocket-tunnel | legacy app | none | app | CF | as above |
| kbve.com | /api/v1 (catch-all: rcon exec, mc lots service/staff, store staff, …), /api/status, /health | legacy app | none | app (staff endpoints 401) | CF | Medium (legacy code) |
| kbve.com | /api/v1/{profile,me,@user}, /forum, /api/v1/bbs, /api/v1/{wallet,store,market,inventory,referral}, /api/v1/osrs, /graphify, /_kbve | profile/forum/bbs/wallet/osrs/graph/kbve-cdn | none | per-service JWT | CF | OK |
| kbve.com | / | kbve-web | none | public site | CF | OK |
| metrics.kbve.com, metrics.rareicon.com | / | metrics | none | ingest is per-IP limited, but the limit is **spoofable** (F5) | CF | Medium |
| discord.sh | /api/v1/ballot, /api, / | ballot, discordsh, web | none | ballot per-IP limit is **spoofable** (F5) | CF | Medium |
| chat.kbve.com | / | irc-gateway | none | gateway JWT | CF | OK |
| irc.kbve.com | / | irc-redirect | none | — | origin .74 (80/443 closed) | Info, dead |
| arpg / mmorpg / friendslop.kbve.com, game.cryptothrone.com | /ws, /token, /healthz, / | game servers + web | none | game tokens | CF | OK |
| wss.rareicon.com | /ws, /token, /healthz, /version | rareicon-game | none | game token | **origin** (gateway.kbve.com) | OK (intended) |
| rareicon.com, api.rareicon.com | /, /play, /referral, /mail | rareicon web, wallet, mail-service | none | public | CF | OK |
| api-beta.chuckrpg.com | allow-listed OWS paths | rows | none | X-CustomerGUID (401) | CF | OK |
| jobs.kbve.com, cityvote, cryptothrone, chuckrpg, rentearth, herbmail, meme.sh (+ /mail) | / | static/web | none | public | CF | OK |
| hs.kbve.com:8443 | / | headscale | none | headscale keys | origin | OK |

Not routed anywhere, and so not internet-reachable over HTTP: Prometheus, Alertmanager, ClickHouse (except through the legacy proxy), RabbitMQ management, pgAdmin, Kubernetes Dashboard, Hubble (disabled), MinIO console, Kong, pg-meta directly, and the Stalwart admin UI.

## 2. Non-HTTP and L4 exposure (one TCP connect each)

| Address:port | What | Source | Result |
|---|---|---|---|
| .74:6443 / 50000 / 10250 | kube-apiserver / talos apid / kubelet | host | OPEN (known) |
| .74:**50001** | talos trustd | host | **OPEN** |
| .74:**2379 / 2380** | **etcd** client / peer (mTLS) | host | **OPEN** |
| .74:**9100** | node-exporter, hostNetwork | pod | **OPEN, unauthenticated** (GET 200, 705 KB) |
| .74:**9964** | cilium-envoy metrics | hostNetwork | **OPEN, unauthenticated** (1.9 MB: every cluster/route/upstream name) |
| .74:**9963** | cilium-operator metrics | hostNetwork | **OPEN, unauthenticated** |
| .74:**4240** | cilium health | hostNetwork | **OPEN** |
| .74:30022 | forgejo-ssh NodePort | Service | OPEN (git ssh, intended?) |
| .74:**31432 / 30944 / 3xxxx** | NodePorts of *every* LoadBalancer Service (gateway, BBS, smtp, UDP games) | KPR NodePort on all addresses | OPEN, so the VIP can be bypassed via the node IP |
| .74:25565 | mc-velocity hostPort (arc-runners ns) | pod | OPEN (intended, mc.kbve.com) |
| .71:80 / 443 | Cilium gateway | LB | OPEN; :80 serves every route in plaintext (no redirect) |
| .71:22, 6400, 6401 | kbve-bbs SSH + PETSCII/ANSI **telnet** (plaintext) | LB | OPEN |
| .71:465, 587 | Stalwart SMTP submission | LB | OPEN (auth by Stalwart) |
| .71:25 | Stalwart MX | LB | filtered from the probe host (likely an outbound-25 block at the prober), not conclusive |
| .71:993 / 143 | IMAP | — | not exposed |
| .71:8443 | headscale (Envoy GW) | LB | OPEN |
| .71 UDP 7977 / 7981 / 7985 / 3478 | arpg / friendslop / rareicon game, headscale STUN | LB | configured (UDP not probed) |
| hostPort UDP 7087 (rows beta), TCP 7342 (mc-fabric) | arc-runners pods | pod | 7342 closed |

## 3. Proxy policy posture

- Cilium gateway: `gateway-api-use-remote-address=true` and `xff-num-trusted-hops=0`.
  - Envoy therefore *appends the real peer*. That is correct, but behind Cloudflare the peer is the CF edge.
  - Any app that wants the real client IP must read `CF-Connecting-IP` *only when the peer is a CF range*. `services/wallet/src/referral.rs::extract_client_ip` does this; metrics and ballot don't (F5).
- No rate limits, connection limits, request-size limits or timeouts exist anywhere on the Cilium gateway (Cilium can't express them). On origin-bypass traffic, nothing protects the backends.
- `envoy-access-log-enabled=false`: there's no edge access log at the origin, so direct-to-origin traffic leaves no trail.
- TLS: TLS 1.2 and 1.3 are negotiated. The 1.0/1.1 check was inconclusive because the local OpenSSL lacks them; Envoy's default minimum is 1.2.
- **No HSTS** from either the origin or Cloudflare (`kbve.com` and `rareicon.com` checked). The origin sends `x-frame-options: DENY` and a referrer-policy.
- Envoy Gateway side:
  - The only BTP is headscale upgrades.
  - There's no ClientTrafficPolicy.
  - SecurityPolicies: apikey on supabase rest/auth/realtime/storage, and CORS on supabase-gateway with `allowCredentials: true` that includes `http://localhost:{3000,3333,4321}` origins.

## 4. Findings

**F1 High — more control-plane and metrics ports are public than the known 6443/50000/10250.**
- Evidence: TCP connects to .74 succeed on 2379/2380 (etcd), 50001 (trustd), 9100/9964/9963 (unauthenticated metrics; GETs returned 200) and 4240.
- etcd needs a client cert, but it's still a pre-auth TLS attack surface on the cluster's data store.
- The 9964 Envoy metrics enumerate every internal service and route.
- Root cause: `enable-host-firewall=false` and no Talos ingress firewall.

**F2 High — every LoadBalancer Service is also open on NodePorts at the node IP.** KPR serves NodePorts on `enp195s0`: 31432 reaches the gateway and 30944 the BBS. Any future source-range restriction on the VIP is bypassable via .74:3xxxx.

**F3 High (blast radius, partly known) — legacy `ghcr.io/kbve/kbve:1.0.296` serves about 30 `/dashboard/*/proxy` routes plus a catch-all `/api/v1`.**
- Its source isn't in this repo, and its own JWT + `DASHBOARD_VIEW` check is the only control.
- It holds these credentials:
  - Supabase service_role and JWT secret
  - PG RW URL
  - ArgoCD and Forgejo tokens
  - S3 keys
  - Valkey password
  - Vibeshine and Reel tokens
- **New:** its SA `kbve-app` is bound to ClusterRole `kbve-kubevirt-manager`, which grants `apps/deployments,deployments/scale: get,list,patch,update` **cluster-wide**.
  - RCE in this app is therefore cluster takeover: patch any Deployment, e.g. in argocd, to run arbitrary images.
- It also accepts `?access_token=` in URLs (tokens end up in logs and Referer).

**F4 Medium (lateral) — Grafana `auth.proxy` trusts `X-WEBAUTH-USER` from anyone.**
- Config: `enabled=true`, no `whitelist`, `auto_sign_up=true`, `auto_assign_org_role=Editor`, and there's no NetworkPolicy on grafana.
- Any compromised pod (game servers face the internet) can send `X-WEBAUTH-USER: admin` to `monitoring-grafana.monitoring:80` and become the Grafana admin.
- The same applies if the legacy proxy forwards client headers.

**F5 Medium — per-IP limits are spoofable through the origin bypass.**
- `services/metrics/src/rest/ingest.rs::client_ip` and `services/ballot/src/limit.rs::client_ip` believe `cf-connecting-ip` unconditionally.
- Anyone hitting .71 directly with `Host: discord.sh` can rotate that header, defeating ballot vote limits and metrics ingest limits.

**F6 Medium — Forgejo password login and API are outside the gate.**
- `/user/login` and `/api/` route straight to Forgejo. `direct.git.kbve.com` is origin-only, so there's no Cloudflare WAF or rate limit in front.
- Combined with no gateway rate limiting, this allows unthrottled password spraying of Forgejo accounts.

**F7 Medium (known) — origin bypass for every CF host:** `--resolve host:443:142.132.206.71` returns the same responses as through CF, and `nope.kbve.com` returns 404 from the origin.

**F8 Low — no HSTS anywhere; the origin :80 listener serves every route in plaintext** (`Host: argo.kbve.com` on http://.71/ returned 401 rather than a redirect).

**F9 Low — supabase CORS allows credentialed requests from `http://localhost:*` origins**, so any local page or malware on a developer's machine can make credentialed calls.

**F10 Low — the BBS telnet ports 6400/6401 are plaintext**, so claim and login flows over them are sniffable.

**F11 Low — Cilium Envoy access logging is off**, so there's no origin-side forensic record.

**F12 Info — stale routes:**
- `mc.kbve.com` → Forgejo API, but the name points at .74, which has no 443.
- `irc.kbve.com` → .74, where :80/:443 are closed.
- `wt.kbve.com` → .71 with no UDP 5001 Service.

## 5. One-MR fixes, each with a check

1. **F1+F2: Talos ingress firewall.**
   - Add a `NetworkDefaultActionConfig {ingress: block}` plus `NetworkRuleConfig` docs to `kube/talos` machine config.
   - Allow 6443/50000/50001 only from the WG range 10.10.0.0/16 and the admin IP.
   - Allow 2379/2380/10250/9100/9963/9964/4240 only from the node itself and the pod CIDR.
   - Do **not** open NodePorts publicly; the LB VIP .71 carries 80/443/8443/22/6400/6401/25/465/587 and the game UDP ports.
   - Optionally set Cilium `nodePort.addresses` to the pod and loopback ranges.
   - Check: from outside, `nc -z -G3 142.132.206.74 {2379,9100,9964,31432,30944}` all fail, and `talosctl -n <wg-ip> version` still works.
2. **F3: shrink `kbve-kubevirt-manager`.**
   - Remove the `apps/deployments` rule from the ClusterRole.
   - If it's needed, add a namespaced Role in only the namespace(s) the dashboard scales.
   - Then schedule removal of the `/dashboard/*` proxy routes from `kbve-routes` as each moves to kbve-gate.
   - Check: `kubectl auth can-i patch deployments -n argocd --as=system:serviceaccount:kbve:kbve-app` returns `no`.
3. **F4: Grafana.**
   - Add a CiliumNetworkPolicy in `kube/monitoring` allowing ingress to grafana only from `app=grafana-gate`, the kbve legacy pod and prometheus.
   - Also set `[auth.proxy] whitelist` if gate IPs are stable (they aren't, so the policy is the real fix).
   - Check: `kubectl get cnp -n monitoring grafana`. The policy verdict shows in `cilium-dbg monitor --type drop` on a test from another ns; that test needs an exec, so leave it to the owner.
4. **F5: use the wallet's peer-checked extractor in metrics and ballot.**
   - Move `is_cloudflare` + `extract_client_ip` into a shared crate (or copy) and call it from `metrics/src/rest/ingest.rs` and `ballot/src/limit.rs`.
   - Check: a unit test where XFF's last hop is `5.5.5.5` and `cf-connecting-ip: 1.1.1.1` resolves to `5.5.5.5`; `cargo test -p metrics -p ballot`.
5. **F6: Forgejo.**
   - Set `[service] ENABLE_PASSWORD_SIGNIN_FORM=false` (OAuth/OpenID only) in `kube/forgejo/application.yaml`, or drop `/user/login` from the gate-bypass rule.
   - Check: `curl -s https://forgejo.kbve.com/user/login` shows no password form; `git push` over direct.git with a token still works.
6. **F7: origin lock for CF hosts.**
   - Move the origin-only names (wss.rareicon, direct.git, hs, mail.herbmail, bbs) to a second LB IP.
   - Restrict .71:443/80 to Cloudflare ranges via the Talos rule in fix 1, or a Cilium host policy `fromCIDRSet` with the CF list.
   - Check: `curl -sI --resolve kbve.com:443:142.132.206.71 https://kbve.com/` times out, while `https://kbve.com/` stays 200.
7. **F8: HSTS and redirect.**
   - Add `sectionName: https-*` on routes, plus one HTTPRoute on `http` that does a `RequestRedirect scheme: https`.
   - Turn on HSTS in Cloudflare (or add a `ResponseHeaderModifier` on the routes).
   - Check: `curl -sI https://kbve.com | grep -i strict-transport` matches, and `curl -s -o /dev/null -w '%{http_code}' -H 'Host: kbve.com' http://142.132.206.71/` returns 301.
8. **F9:** remove the `http://localhost:*` origins from `supabase-cors` (keep them in a dev overlay). Check: `kubectl get securitypolicy -n kilobase supabase-cors -o jsonpath='{.spec.cors.allowOrigins}'` has no localhost.
9. **F11:** set `envoy.accessLog` / `envoy-access-log-enabled=true` in `kube/cilium` values, shipped to Vector. Check: a request shows up in the cilium-envoy logs.
10. **F12:** delete the `mc-git-route` HTTPRoute and the dead `irc-redirect` route or DNS. Check: `kubectl get httproute -n forgejo` shows only `forgejo-route`.

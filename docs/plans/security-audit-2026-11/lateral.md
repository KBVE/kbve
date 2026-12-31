# kbve cluster: lateral movement from one compromised internet-facing pod

Read-only audit, 2026-11-12. Single node `talos-4bn-whr`, Cilium (`enable-policy=default`, host firewall off), Kyverno (no ClusterPolicies; only 2 kilobase ValidatingPolicies), ArgoCD.
Sources: `kubectl get` on pods/svc/routes/rbac/sa/externalsecrets (ExternalSecret *templates* only, `<T>` = placeholder, no values), `auth can-i --list`, one `pg_roles` query. No secret values were read.

## Threat model answer in one paragraph

Any RCE in the main `kbve.com` backend (`kbve/kbve-deployment`, `kbve-app` SA) is cluster-admin in a single step. The pod has an automounted token that can **patch any Deployment in any namespace** (ClusterRoleBinding meant for kasm). It also holds an **ArgoCD admin API key** and the **postgres superuser URL**. Separately, about 15 internet-facing pods hold the **HS256 Supabase JWT secret**. With that secret an attacker can forge a staff `sub`, which gets past every `kbve-gate`: argo, windmill (which injects the superadmin token), grafana, longhorn, forgejo and studio. So the JWT secret is effectively an admin credential too. Only `argocd`, `firecracker`, `valkey`, `arc-runners/buildkitd`, `mail` and a few kilobase/monitoring pods have network policy. Postgres, its poolers, RabbitMQ, ClickHouse and Keeper, the kube API and kubelet:10250 can all be reached from every pod.

## Severity summary

| # | Sev | Finding |
|---|-----|---------|
| C1 | CRITICAL | `kbve:kbve-app` (kbve.com backend, token mounted) has cluster-wide `deployments patch/update` plus VM patch/VNC through ClusterRoleBinding `kbve-kubevirt-manager`. The manifest comment says "kasm namespace". This is cluster-admin: patch `kube-system/coredns` or any `longhorn-system` deployment (PSA privileged, Kyverno has no rules) to privileged + hostPath `/`. |
| C2 | CRITICAL | The kbve.com backend holds `ARGOCD_AUTH_TOKEN` (`kbve/argocd-auth`). `argocd-cm` only defines `accounts.admin: apiKey, login` and `argocd-rbac-cm` has no policy, so the token is the admin key. `argocd-server` NetworkPolicy allows ingress from everywhere, and the `default` AppProject allows `*/*` destinations and `*` repos. Result: create an Application, then cluster-admin. |
| C3 | CRITICAL | Postgres superuser credentials are in internet-facing pods. `postgres` (super, bypassrls) is used by kbve, kbve-wallet, jobboard, kilobase/functions, cryptothrone (envFrom) and discordsh. `supabase_admin` (super) is used by storage-api and realtime-prod. `pg_hba` accepts `0.0.0.0/0 scram`, `enableSuperuserAccess: true`, and there is no NetworkPolicy on the DB. Superuser allows `COPY ... TO PROGRAM`, which gives a shell in the CNPG pod. That pod's SA can read `supabase-superuser`, `internal-ca-key-pair`, `kilobase-s3-secret` (backups) and others. `postgrest-db-config` (role `authenticator`) is built from the same `supabase-postgres/password` as `postgres`, so the password is reused across roles. |
| C4 | CRITICAL | The HS256 `SUPABASE_JWT_SECRET` is in ~15 internet-facing pods: kbve, wallet, forum, jobboard, metrics, irc-gateway, mail, functions, cryptothrone, rareicon game server, all six gates, storage, realtime, rows-beta. With it an attacker can (a) mint `service_role` tokens and bypass RLS through PostgREST/storage, and (b) forge `sub=<staff uuid>`. `crates/kbve/src/gate/auth.rs` checks HS256 locally and then asks `is_staff(sub)`, so the forged token passes every gate. argo-gate injects the Argo bearer upstream; windmill-gate injects `WINDMILL_SUPERADMIN_TOKEN`. |
| H1 | HIGH | No NetworkPolicy (default allow) in 50+ namespaces, including every app namespace except those listed above. Reachable from any pod: `kilobase-rw/ro/r`, `supabase-cluster-*`, `supabase-cluster-pooler-rw/ro` :5432; `rabbitmq-system/rabbitmq` :5672 and management :15672; `clickhouse` :8123/:9000 and keeper :2181; kube API; node `142.132.206.74:10250` (kubelet; Cilium host firewall off). Valkey only admits 7 namespaces, but 5 of them are internet-facing (kbve, discordsh, cryptothrone, irc, forgejo) and already hold `valkey-auth`. buildkitd is correctly limited to gitlab-ci job pods. `rows` and `rows-chuckrpg-beta` have none (known). |
| H2 | HIGH | `monitoring/monitoring-grafana` SA has cluster-wide `secrets get/list/watch` (dashboard and datasource sidecars), token automounted. Grafana is reachable from the internet through grafana-gate, so an RCE in Grafana exposes every Secret in the cluster. |
| H3 | HIGH | The `service_role` key is in frontends that don't need RLS bypass: `kbve-profile`, `kbve-forum`, `kbve-bbs` (SSH LoadBalancer :22 too), `memes`, `mail`, `discordsh/kbve-ballot` (public ballot plus hcaptcha). `kbve-forum`, `kbve-profile` and `memes` read on behalf of users and could use the anon key plus the user JWT. |
| H4 | HIGH | The kbve.com backend env is a credential store: Argo admin key, Forgejo API token, `kilobase-s3` AWS keys (the backup bucket), ClickHouse, Cube, MC rcon x2, reel/vibeshine tokens, Discord and Twitch client secrets, PG superuser URLs x5, service_role, JWT secret, `kasm-vnc-pw` read. One process, every key. |
| H5 | HIGH | `rows-chuckrpg-beta/rows` (api-beta.chuckrpg.com) connects to RabbitMQ as `rabbitmq-default-user`, the operator's administrator user. Management :15672 is reachable from every pod. |
| H6 | HIGH (unverified) | The kbve backend serves `/dashboard/vm/proxy` (gateway rule in `kube/kbve/manifests/kbve-gateway.yaml:552`). `vmService.ts` calls `/apis/kubevirt.io/v1/...` through it, so the backend proxies to the kube API with the `kbve-app` token. If the proxy doesn't allowlist paths, a staff session or a forged staff JWT (C4) can reach C1 over the internet with no RCE needed. The axum-kbve source isn't in this tree, so I couldn't confirm. |
| M1 | MEDIUM | `cryptothrone` pod sets `automountServiceAccountToken: true`. Its SA can only create `gameserverallocations` and read fleets, but the pod also envFroms `supabase-shared` (postgres superuser URL, JWT secret, service key) and `cryptothrone-discord`. |
| M2 | MEDIUM | `rareicon` game server (UDP LoadBalancer :7985, wss) holds `SUPABASE_JWT_SECRET` but only needs to verify tokens. It also holds `STEAM_WEB_API_KEY` (publisher key). The agones-sdk token is automounted; its rights are normal (`gameservers patch`, events). |
| M3 | MEDIUM | `kilobase/realtime-prod` uses `supabase_admin` (superuser). Upstream realtime uses `supabase_admin` too, but here it sits next to `RELEASE_COOKIE` (Erlang distribution) with no NetworkPolicy on port 4369/epmd. |
| L1 | LOW | `system:authenticated` gets KubeVirt `kubevirt.io:default`, `cdi config-reader` and `instancetype view`. Every SA can list kubevirts/VM types (info leak only). |
| L2 | LOW | `headscale` SA can create secrets in its namespace and read/write `headscale-api-key`. This is by design. |

### Known items, confirmed unchanged
- `longhorn-system/longhorn-support-bundle` is bound to `cluster-admin`. The SA is idle; its token is minted when a bundle runs.
- `argocd-server` has cluster-wide `*: get/patch/delete` plus `jobs create` (upstream). The application-controller has `*:*`.
- Only one AppProject exists (`default`), with destinations `namespace:* server:*` and sourceRepos `*`.
- Pod security: nothing new outside the known list. Privileged, host-level workloads are all infra: buildkitd, the firecracker caps, the kubevirt virt-handler (hostPID, privileged), longhorn manager/instance-manager/csi/share-manager (hostPath `/`), node-exporter (hostNet, hostPID, `/`), spod, vector `/var/log/pods`, reel gluetun `NET_ADMIN`.
- PSA labels: missing on `discord` and `kbve-mmorpg` (known), and on `cilium-secrets` and `kube-*` (system). `kubevirt` and `longhorn-system` set only `enforce=privileged`. Privileged-enforce app namespaces: `angelscript`, `factorio`, `palworld`, `kasm`, `reel`, `arc-runners`. `arc-runners` is the important one: it runs buildkitd and is where the GitLab runner SAs live.

## Per internet-facing workload

SA rights are from `auth can-i --list`, leaving out the KubeVirt read noise every SA gets. "No token" means `automountServiceAccountToken: false`.

| Workload (route) | SA / token | Secrets held (name:key) | Reach / notes | Sev |
|---|---|---|---|---|
| kbve/kbve-deployment (kbve.com :4321/:5000) | kbve-app, **token mounted**; cluster-wide deploy patch/update, VM patch, VNC; `kasm/kasm-vnc-pw` get | argocd-auth:argocd-auth-token; supabase-shared: db-url(postgres) x5, service-role-key, jwt-secret, anon, twitch; kilobase-s3 AWS keys; clickhouse-credentials; cube; forgejo-deploy-keys:api-token; mc-rcon x2; reel, vibeshine x2; referral; arpg-discord client secret; valkey-auth; chuckrpg guid | everything (no NP); supabase-auth CNP explicitly allows it | **CRIT** |
| kbve/kbve-wallet (kbve.com, rareicon.com) | default, no token | supabase-shared db-url(**postgres**) rw/ro/any, service-role, jwt-secret; valkey; referral | everything | CRIT |
| kbve/jobboard (jobs.kbve.com) | jobboard-sa, no token | supabase-shared db-url(**postgres**) x3, jwt-secret | everything | CRIT |
| kbve/kbve-forum | default, no token | service-role, jwt-secret, anon, valkey | everything | HIGH |
| kbve/kbve-profile | default, no token | service-role, anon, twitch client secret | everything | HIGH |
| kbve/kbve-bbs (+ LB :22/:6400/:6401) | default, no token | service-role, anon, valkey, ssh host key | everything | HIGH |
| kbve/metrics (metrics.kbve.com) | metrics-sa, no token | clickhouse password, metrics-service-token, jwt-secret | everything | HIGH |
| kbve/graph, kbve-web, kbve-cdn, kbve-osrs | default, no token | none | everything | LOW |
| kilobase/functions (api.kbve.com) | default, no token | supabase-shared db-url(**postgres**, pooler) rw/ro, service-role, jwt-secret, clickhouse creds, hcaptcha, mc-rcon x2 | egress unrestricted (CNP is ingress-only) | CRIT |
| kilobase/storage-api | default, no token | DATABASE_URL(**supabase_admin**), jwt secret, service key | egress unrestricted | CRIT |
| kilobase/realtime-prod | default, no token | supabase-superuser:password (DB_USER=supabase_admin), jwt secret, service key, RELEASE_COOKIE, DB_ENC_KEY | egress unrestricted | CRIT |
| kilobase/supabase-auth | default, no token | gotrue-database url, supabase-postgres:password, jwt secret + jwt-keys, discord/github/twitch OAuth secrets, hcaptcha | as upstream | MED |
| kilobase/postgrest | postgrest-sa, no token (SA can get `supabase-jwt`, `supabase-cluster-app`) | PGRST_DB_URI(authenticator, **same password source as postgres**), jwks | — | HIGH (pw reuse) |
| kilobase/supabase-gateway, studio-gate | no token | studio-gate: jwt secret, anon | — | via C4 |
| discordsh/discordsh (discord.sh) | discordsh-sa, no token | service-role, supabase-postgres-password rw/ro url (user **postgres**), valkey | everything | CRIT |
| discordsh/kbve-ballot | discordsh-sa, no token | **service-role**, anon, hcaptcha | everything | HIGH |
| discordsh/discordsh-web | default, no token | none | — | LOW |
| cryptothrone/cryptothrone (cryptothrone.com) | cryptothrone-sa, **token mounted**; allocation create | envFrom supabase-shared (**postgres URL**, jwt, service key), cryptothrone-discord, cryptothrone-valkey | everything | CRIT (via C3) |
| irc/irc-gateway (chat.kbve.com) | default, no token | ergo-jwt-key, valkey URL, jwt-secret | everything | HIGH (C4) |
| mail/mail (herbmail, meme.sh, rareicon.com) | mail-sa, no token | mail_discord DB url (scoped role, good), service-role, jwt-secret, stalwart hook, mail-discord secret | CNP ingress allowlist only | HIGH |
| memes/memes (meme.sh) | memes-sa, no token | service-role, anon | everything | HIGH |
| rareicon/rareicon-server (UDP LB, wss) | agones-sdk, token mounted; gameservers patch | netcode private key, STEAM_WEB_API_KEY, jwt-secret | everything | MED |
| rareicon/rareicon-deployment | default, no token | none | — | LOW |
| rows-chuckrpg-beta/rows (api-beta.chuckrpg.com) | rows-instancelauncher, token mounted, no rights | db-url(ows, scoped), **rabbitmq default admin amqp-url**, jwt-secret, fleet-restart token, customer guid | everything; no NP (known) | HIGH |
| rentearth/axum-rentearth | rentearth-sa, no token | envFrom axum-rentearth-secrets | everything | MED |
| chuckrpg/chuckrpg | chuckrpg, no token | envFrom chuckrpg-secrets | everything | MED |
| forgejo/forgejo (forgejo.kbve.com, NodePort ssh 30022) | default, token mounted, no rights | forgejo-admin username/password, forgejo-db (scoped role), lfs-jwt, valkey | everything | MED |
| headscale/headscale (+edge, stun LB) | headscale, token mounted; secrets create, headscale-api-key rw | — | everything | MED |
| stalwart (LB 25/587/465) | default, no token | stalwart-db (scoped), recovery-admin, hook secret, tls | everything | MED |
| */\*-gate (argo, grafana, longhorn, windmill, forgejo, studio) | no token | jwt-secret + anon; argo-gate: Argo bearer; windmill-gate: **superadmin token** | gate needs `is_staff(sub)` on a JWT anyone with the secret can forge | CRIT (C4) |
| monitoring/monitoring-grafana (behind gate) | **cluster-wide secrets read**, token mounted | — | — | HIGH |
| kbve-mmorpg game + web, friendslop, arpg, herbmail-web, cityvote, irc-redirect | agones-sdk or default | netcode key (mmorpg) | everything; kbve-mmorpg has no PSA | LOW |

DB roles (from `pg_roles`): the superusers are `postgres` and `supabase_admin`. `bypassrls` is held by `service_role`, `supabase_read_only_user` and `windmill_admin`. App roles that are correctly scoped (not super, no bypassrls): `forgejo`, `ows`, `stalwart`, `mail_discord`, `windmill_user`, `store_api_owner`. Windmill connects as `postgres` (search_path=windmill), not `windmill_user`.

## Prioritized fixes, one MR each

### 1. Scope `kbve-app` to kasm and the VM namespace (closes C1, most of H6)
`kube/kbve/manifests/kubevirt-rbac.yaml`: split the ClusterRole. Move the `apps/deployments(+scale)` rule into a `Role` in `kasm` (deployments live there: `kasm-vpn`). Move the kubevirt rules into a `Role` in `angelscript` (the only VM, `windows-builder`). Then delete the ClusterRoleBinding.
- **Check:** `kubectl auth can-i patch deployments -n kube-system --as=system:serviceaccount:kbve:kbve-app` gives `no`; the same in `-n kasm` gives `yes`; `kubectl auth can-i patch virtualmachines.kubevirt.io -n default --as=...` gives `no`.
- **Could break:** the dashboard VM/kasm panels if `VM_NAMESPACE` or the kasm code touches another namespace. Grep `VM_NAMESPACE` in `apps/kbve/web/src/components/dashboard/vmService.ts` before landing, and also check that the backend proxy behind `/dashboard/vm/proxy` allowlists paths.

### 2. Take the Argo admin key out of the web backend (C2)
Create a read-only Argo local account (`accounts.dashboard: apiKey`, `policy.csv: p, dashboard, applications, get, */*, allow`). Mint its token into `argocd-auth`. Disable `admin` apiKey if nothing else uses it. Separately, add a second AppProject for app namespaces with explicit destinations, so an Application cannot target `kube-system` or `argocd`.
- **Check:** `argocd account can-i create applications '*' --account dashboard` gives `no`; the dashboard argo panel still lists apps.
- **Could break:** argo-gate also injects this token upstream (`GATE_UPSTREAM_BEARER`). Give the gate its own token or role, or staff lose write in the Argo UI.

### 3. Stop handing out `postgres` (C3)
Change the `supabase-shared` ExternalSecret templates (kbve, cryptothrone, arpg, firecracker, herbmail, memes, rentearth, kilobase) and `discordsh/supabase-postgres-password` to per-service non-super roles, following the existing `ows`/`mail_discord`/`forgejo` pattern. Use dbmate migrations for the role grants. Move storage-api to `supabase_storage_admin`. Move windmill to `windmill_user`/`windmill_admin`. Give `authenticator` its own password source. Drop the `0.0.0.0/0` / `::0/0` pg_hba lines; 10/8 covers pods.
- **Check:** `select usename, client_addr, count(*) from pg_stat_activity group by 1,2` shows no `postgres` or `supabase_admin` from app pod IPs; the apps' smoke tests pass.
- **Could break:** any query touching schemas or functions the new role lacks grants on. This is the biggest MR; do one service per commit (wallet first, since it is the most exposed).

### 4. Default-deny ingress for the data tier (H1, limits C3/H5)
- `kilobase`: a CiliumNetworkPolicy on `cnpg.io/cluster: supabase-cluster` and the pooler pods allowing 5432 only from the namespaces whose ExternalSecrets point at it: kilobase, kbve, discordsh, cryptothrone, mail, forgejo, windmill, rows*, stalwart, clickhouse (PG engine), cube. Also allow cnpg-system (operator 8000/status), monitoring (9187) and `host`.
- `rabbitmq-system`: 5672 from `rows*` and `arc-runners` (launcher); 15672 from the operator only.
- `clickhouse`: 8123/9000 from kbve, kilobase, vector, cube, metrics; keeper 2181 from clickhouse only.
- **Check:** `kubectl -n <ns> get cnp`; then in Hubble, `hubble observe --verdict DROPPED -n kilobase` for 24h before switching enforcement on. Equivalently, land first with the policy matching a canary label.
- **Could break:** any consumer missing from the allowlist (CronJobs, dbmate jobs from `gitlab-ci`, backup-restore-test, `firecracker`). Build the allowlist from the `kilobase-remote-secret-store` RoleBinding list in this report.

### 5. Default-deny per app namespace, starting with the internet-facing ones (H1)
For each of `kbve`, `discordsh`, `cryptothrone`, `irc`, `memes`, `mail`, `rows`, `rows-chuckrpg-beta`, `rentearth`, `chuckrpg`, `herbmail`, `forgejo`, `headscale`, `stalwart`, `rareicon`:
- ingress allowed from the gateway (`k8s:io.kubernetes.pod.namespace: kbve` with label `io.cilium.gateway/owning-gateway` / envoy-gateway pods) plus `host`;
- egress allowed to kube-dns, `world` on 443, and the specific internal services above;
- `kube-apiserver` egress only where a token is actually used (kbve, headscale, agones game servers).
- **Check:** pod-to-pod `curl` from an ephemeral debug pod in an unlisted namespace to `kbve-service:4321` times out; no new DROPPED verdicts for listed flows.
- **Could break:** Agones game servers need the SDK sidecar's apiserver egress. Webhooks from external services (stalwart hooks to mail, Steam callbacks) need explicit rules. Go one namespace per commit.

### 6. Grafana sidecar without cluster-wide secrets (H2)
In the kube-prometheus-stack values, set `sidecar.dashboards.resource: configmap` and `sidecar.datasources.resource: configmap`, or set `searchNamespace` to the monitoring namespace. The chart then emits a namespaced Role.
- **Check:** `kubectl auth can-i list secrets -n kilobase --as=system:serviceaccount:monitoring:monitoring-grafana` gives `no`.
- **Could break:** any datasource provisioned from a Secret (ClickHouse/PG passwords). Convert those to an ExternalSecret mounted into grafana's own namespace.

### 7. Asymmetric JWT, so verifiers hold only the public key (C4)
`supabase-jwt-keys` (GOTRUE_JWT_KEYS) and `supabase-jwt-vendor:public-jwks` already exist. Switch kbve-gate (`crates/kbve/src/gate/auth.rs`, HS256-only today), rareicon, irc-gateway, metrics, wallet, forum and jobboard to JWKS verification. Then remove `supabase-shared:jwt-secret` from their ExternalSecrets, and rotate the HS256 secret and the service-role and anon keys once the last HS256 verifier is gone.
- **Check:** `kubectl get externalsecret -A -o json | jq` shows no `supabase-jwt/secret` reference outside kilobase/auth; forging HS256 against the gate returns 401.
- **Could break:** legacy HS256 tokens in clients and anything still minting with the shared secret, such as server-side admin calls. Run a dual-verify window.

### 8. Trim the service_role key from frontends (H3)
Drop `SUPABASE_SERVICE_ROLE_KEY` from kbve-forum, kbve-profile, memes and kbve-ballot, and use the anon key plus the forwarded user JWT. Where server-only writes are needed, give them a narrow RPC (`security definer`) instead.
- **Check:** grep the four services for `service_role` usage paths; run their e2e.
- **Could break:** admin or moderation endpoints in forum/bbs that write cross-user rows.

### 9. RabbitMQ least privilege (H5)
Add a `rows` `User` and `Permission` CR (vhost-scoped, configure/write/read on its own exchanges) via the messaging-topology operator, and point `rows-rabbitmq-credentials` at it.
- **Check:** `rabbitmqctl list_permissions` shows `rows` scoped and not `administrator`.
- **Could break:** the instance launcher declaring exchanges or queues outside the regex.

### 10. Hygiene
- Set `automountServiceAccountToken: false` on the cryptothrone Deployment, the forgejo `default` SA, and `rows-instancelauncher` (none of them use the API).
- Add PSA `baseline` enforce labels to `kbve-mmorpg` and `discord`.
- Split the kbve backend env (H4) so that S3 backup keys, rcon and the Forgejo token live in the service that needs them.
- Each of these is a one-line check: `kubectl get pod -o jsonpath='{..automountServiceAccountToken}'` and `kubectl get ns --show-labels`.

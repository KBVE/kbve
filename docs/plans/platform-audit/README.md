---
audited: 2026-11-26
status: partial
issues: [149]
---

# platform-audit — 2026-11-18

Tracked in [#149](https://gitlab.com/kbve/workspace/-/work_items/149).

Ten read-only audits across the platform. The SQL half (137 migrations plus the
live catalog and the Supabase advisor list) is in
[sql-migration-audit](../sql-migration-audit/README.md). This page is the rest:
Kubernetes, CI/CD, Rust services, edge functions and Windmill, browser code.
Findings marked **verified** were re-checked by hand after the audit.

The pattern across all of it: **a few very strong secrets are copied
everywhere, and the walls between workloads are thin.** The Postgres superuser
login, the Supabase JWT signing secret, the service_role key, the Windmill
superadmin token and the GitLab push token each sit in many places, several
of them running other people's code. One leak in the weakest holder is a
leak of the whole platform. Most of the fixes below are the same move: give
each consumer its own narrow credential, and put a network wall around what
holds data.

## Tier 1 — whole-platform compromise from one foothold

| # | Finding | Where | Status | Owner |
| --- | --- | --- | --- | --- |
| 1 | The Postgres **superuser** URL (`postgres://postgres:…`) is in ~12 namespaces, including `firecracker-direct`/`-net` (run user code in microVMs), Windmill workers, and public game servers. No network policy selects the CNPG or pooler pods. A breakout in any of them is `COPY … TO PROGRAM` on the database. | `kube/firecracker/manifests/firecracker-net-externalsecret.yaml:46`, `kube/kilobase/manifests/postgres-cluster.yaml`, `kube/kilobase/manifests/cross-namespace-rbac.yaml` | verified | needs owner — per-service CNPG managed roles (OWS and Stalwart already have them), then a CNP on the database |
| 2 | Windmill logs into the database as `postgres` (a superuser); workers have no NetworkPolicy; its superadmin token is in five workloads (gate, discordsh, kbve-workflows, instance-config, CI). | `kube/windmill/application.yaml:73-98`, `windmill-externalsecret.yaml:52` | verified (`rolsuper = t`, 0 policies) | needs owner |
| 3 | `GITLAB_PUSH_TOKEN` is injected into every job on the unprotected runner, MR pipelines included; it pushes to `main`, which ArgoCD deploys. It was the owner's personal token (api, manage_runner, k8s_proxy). | `kube/gitlab/runners/manifests/values.yaml:150-176`, runner 56421271 `not_protected` | replaced (`484dd23cc`) by project token `ci-push`, write_repository only; the owner's token stays live by decision | open: mount only on the protected deploy runner |
| 4 | The MacBook shell runner takes unprotected and untagged jobs, running as the user with `~/.ssh`, docker and glab credentials and `.env` in reach. | runner 57085598 | fixed 2026-11-20: `ref_protected`, untagged off (its only job, rareicon-game-dist-macos, runs on `main`) | done |
| 5 | Supabase JWT **signing** secret in 19 namespaces (all five kbve-gates, game servers, irc, rows…), service_role key in 15; edge `main` hands both to every function. Anyone holding it signs service_role or staff tokens. | `kube/**/external*secret*.yaml`, `services/functions/deno/functions/main/index.ts:202-208` | traced | needs owner — verifiers move to JWKS (ES256), signing secret only in GoTrue |
| 6 | The Talos node accepts all inbound on its public IP except kubelet: apiserver 6443, apid 50000, trustd, etcd reachable from the internet (all mTLS/token, so one CVE away). | `kube/talos/patches/kubelet-firewall.yaml` | traced (live nftables `policy accept`) | needs owner — default-block, allow 6443/50000 only from wg0 and the operator |

## Tier 2 — high, one feature or one class of user

| Finding | Where | Status |
| --- | --- | --- |
| discord bot: `check_tier` returns allowed when there is no guild member, so `/github merge`, `/github dispatch`, `/restart` work from a DM; admin commands are not `guild_only` | `apps/discordsh/bot/src/discord/github_permissions.rs:229`, `commands/admin.rs` | fixed `b4ef37a7` (ships with the next discordsh-bot release after 0.1.40) |
| discord bot: `/gh claim` from another guild assigns with the bot's env GitHub token — `resolve_github_token` prefers the env token over the user's own link | `apps/discordsh/bot` | fixed `7ee95ae2`: the env token is used only in the home server; elsewhere reads and writes use that server's own vault PAT (no per-user token is stored) |
| discord bot: the HTTP restart/shutdown routes on `shard_manager` have not been audited | `apps/discordsh/bot` | fixed `7ee95ae2`: audited, none exist — the health server serves only GET `/health` and `/healthz`; restart is reached only by `/restart` and the status button, both behind `access::admin` |
| Branch builds can publish real version tags and `:latest` (incl. `base-builder`); no registry tag protection | `apps/*/ci.yml` manual rules, `.gitlab/ci/templates.yml:301-324` | traced |
| MR and release jobs share one writable Rust cache and one privileged, unauthenticated buildkitd | `values.yaml:99-101`, `kube/github/runners/manifests/buildkitd.yaml` | traced |
| Supabase access token in a JS-readable cookie on `.kbve.com`, sent to every subdomain (windmill, grafana, argo, forgejo…); nothing reads it | `packages/astro/src/auth/cross-domain.ts:19-36` | verified |
| `/login?redirect_to=` sends a signed-in user's access token in the URL to any `*.kbve.com` host, not just the gates | `apps/kbve/web/src/components/auth/gateBounce.ts:3-5` | verified |
| Any staff bit gets raw Minecraft RCON; the blocklist checks only the first word (`execute run op`, `minecraft:stop`) | `services/functions/deno/functions/mc/admin.ts:183-247` | traced |
| Any staff bit becomes a Windmill developer on workers that expose `MAIL_DISCORD_SECRET` to every script | `crates/kbve/src/gate/windmill.rs:126-136`, `kube/windmill/application.yaml:84-91` | traced |
| Longhorn has no off-node backup target: forgejo repos, mailboxes, ClickHouse, RabbitMQ, IRC, the CDN bundle store exist only on this node, `reclaimPolicy: Delete` | live BackupTarget empty | traced (live) |
| Auto-prune on stateful apps with no `Prune=false` on ClickHouseInstallation, RabbitmqCluster, stalwart/ergo/kbve-cdn/forgejo PVCs | `kube/*/application.yaml` | traced |
| rows: unauthenticated Argon2 on the async runtime per `x-service-key` → anyone can stall the pod | `services/rows/src/supabase.rs:149-161`, `ws.rs:178` | traced |
| firecracker public proxy forwards visitors' Cookie/Authorization into guests, returns guest Set-Cookie/HTML on kbve.com; persistent VMs skip the jailer | `services/firecracker/src/main.rs:2099-2197, 3254` | traced (axum-kbve in front not checked) |
| No CSP or HSTS on any site while sessions live in IndexedDB/localStorage | `apps/*/server/src/http.rs` | traced |

## Tier 3 — medium

- **Network:** no policies in `windmill`, `clickhouse`, `rabbitmq-system` and `gitlab-ci`. ClickHouse admin is limited only to the pod CIDR, with an unsalted hash in git. Valkey admits all of `arc-runners`.
- **CI:**
  - ~~no protected environments, so any Developer can play `dbmate-up`~~ `kilobase-prod` protected, Maintainers deploy (2026-11-20);
  - the deploy-MR check doesn't bound the diff;
  - "pipelines must succeed" is off;
  - no base image is pinned by digest, and there's no dependency bot.
- **Chat:** System messages can be forged. One account can exhaust ergo's 12-per-CIDR limit.
- **Spoofable IP headers:** metrics telemetry has no auth and is spoofable by `user_id`. Ballot and metrics rate limits trust `cf-connecting-ip`.
- **Money:** Stripe top-ups are credited without `payment_status == paid`. rareicon guest tokens are unlimited, and each new guest gets a starter kit.
- **Edge functions:**
  - gh-webhook lets one guild overwrite another guild's issue cache;
  - forum `thread.get` returns drafts and pending threads;
  - argo `app-status` gives full Application specs to view-only staff.
- **Browser:**
  - jobboard media URLs are unvalidated and framed without a sandbox;
  - the Kasm viewer is same-origin with scripts allowed;
  - the `packages/rn` plugin sandbox gives no isolation;
  - OAuth uses the implicit flow, so tokens land in the URL fragment (rn already uses pkce).
- **Certificates:** the internal CA renews on **2026-11-24** with a new key, and nothing watches the certs it signed: replication TLS and argocd-gate's pinned CA.
- **Gate cookies:** they are `.kbve.com`-wide, and every gateway listener takes routes from any namespace.

## Tier 4 — low

- **firecracker:**
  - no caps on vCPU, memory or timeout (a `u32` cast wraps);
  - the `health_path` prober is a blind SSRF;
  - the deploy entrypoint isn't validated.
- **Auth:** jedi prefers the user-editable `user_metadata.kbve_username` over the signed claim. Cookie-accepted tokens make bodiless POSTs CSRF-able from sibling subdomains.
- **Content:**
  - a forum `//host` image bypasses the allowlist;
  - a BBS claim code can bind an attacker's key to the victim;
  - the Velocity forwarding secret is in plaintext;
  - a ClusterRole is used where a Role would do (clickhouse ESO);
  - edge-runtime remote imports have no lockfile.

## Fixed so far

| Fix | Commit |
| --- | --- |
| discordsh `proxy_*` revoked, forum moderation log closed, role mailboxes banned, workflows RLS and RPC guards | `9361ac2e` (applied by dbmate-up) |
| workflows resumes only image-shipped definitions | `9361ac2e`, released 0.1.2 |
| workflows input never names what runs; webhooks bind timestamp + slug and are accepted once | `b2e425a1`, released 0.1.3 |
| discord bot refuses privileged commands in DMs and outside the home server; cleanup/restart buttons gated | `b4ef37a7` |
| internal CA keeps its key at renewal (`rotationPolicy: Never`, 10y); live at revision 8, next renewal 2026-11-24 reuses the key. After it, renew `argocd-server-tls` and `kbve-internal-ca-tls` once (signed by a key the CA already rotated away from) and restart argocd-gate, argocd-server and kbve | `5b3698fa` |
| CI push token is project token `ci-push` (write_repository, Maintainer, expires 2027-11-19), no longer the owner's personal token; job secret verified | `484dd23cc` |
| forgejo's DB password generated by ESO and enforced by CNPG managed roles; cutover done (pod restarted, connections verified). Cleanup later: sealed `forgejo-db-credentials` and its seal script | `9436a07c` |

## Order of work

1. **Owner actions, today:** (stalwart's role is already CNPG-managed from a sealed secret, so its dev password is gone) move the push token to the deploy runner. (Mac runner and `kilobase-prod` protected 2026-11-20.)
2. **Credentials, one at a time with each service's owner:** per-service database roles, ending the superuser URL everywhere (firecracker first, since it runs user code); Windmill's own role and scoped tokens; JWKS verification so the signing secret leaves every verifier.
3. **Walls:** a NetworkPolicy on the database pods, default-deny in windmill/clickhouse/rabbitmq/gitlab-ci, the Talos ingress firewall.
4. **Code fixes, small and independent:**
   - the discord bot DM check;
   - the gate redirect allowlist;
   - deleting the shared token cookie;
   - the RCON allowlist;
   - the rows Argon2 path;
   - the firecracker proxy headers;
   - the Stripe `paid` check;
   - CSP and HSTS, report-only first.
5. **Durability:** `Prune=false` (d23bef8a5), Kyverno delete guards (e9660f4d9) and Retain on the durable PVs are done. Off-node volume backups wait for the in-house WireGuard backup host; S3 is for barman's Postgres backups only.
6. **Before 2026-11-24:** decide the internal CA's rotation policy.

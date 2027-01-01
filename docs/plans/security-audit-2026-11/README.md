---
audited: 2026-12-31
status: partial
issues: [134]
---

# Security audit, 2026-11-13

Tracked in [#134](https://gitlab.com/kbve/workspace/-/work_items/134).

Six read-only passes over the live cluster, the database catalog and the code,
after issue #2's re-check found the anon key reaching `SECURITY DEFINER`
functions. Each finding marked ✅ was re-checked by hand against the live
system before it was written here. Area detail, evidence and per-finding fix
proposals are in the files beside this one:

| File | Scope |
| --- | --- |
| [db-a.md](db-a.md) | Postgres: `public`, `discordsh`, `forum`, `meme` |
| [db-b.md](db-b.md) | Postgres: `profile`, `rentearth`, `mc`, `gh`, `authz`, `tracker`, storage, graphql, and the unserved schemas |
| [edge.md](edge.md) | Everything the internet reaches: routes, gates, ports, origin bypass |
| [lateral.md](lateral.md) | One compromised pod: RBAC, secrets held, network reach, DB roles |
| [services.md](services.md) | Authn/authz in the services' code |
| [secrets.md](secrets.md) | Credentials in the tree, history, bundles and CI |

## Already closed

- `20261113020000_harden_anon_grants` (applied 2026-11-13): `service_load_profile`, the
  kilobase extension's objects, the realtime helpers and broad policies,
  `tracker` PUBLIC grants, `user_search`. Verified with the public anon key.
- `942de232`: the kilobase extension closes what it makes at install; ships
  with the next kilobase image.

## Closed since

Checked against the code on 2026-12-31. The tables below are the original
findings and are not edited as they close.

- RabbitMQ and ClickHouse accept only their listed clients.
- ballot, metrics and the edge functions believe `cf-connecting-ip` only from a
  Cloudflare peer.
- kbve-gate checks `Origin` on cookie writes and WebSocket upgrades.
- The markdown image allowlist resolves `//host` the way a browser does.
- rows refuses password sign-in and registration unless `ROWS_LEGACY_AUTH` is on.
- firecracker-ctl bounds CPU, memory and time, and refuses `boot_args`.
- The BBS saves an SSH key only when the player asks for it.
- Every edge function checks the caller's role, apart from `forum`, which
  signed-out readers use.
- No localhost origins in CORS, no stale `mc-git` or `irc-redirect` routes, and
  no `.env` in the kilobase build.
- The RareIcon WebSocket takes 64 KiB at most before a token is checked.
- Comments, tags, reactions, bids and attachments follow their parent's
  visibility, once `20261231235500` is applied.

## Where it stands

One compromised internet-facing pod in `kbve` can take the cluster, by four
independent paths (C1–C4). Fix those first; everything else narrows reach.

### Critical

| # | Finding | Detail | |
| --- | --- | --- | --- |
| C1 | `kbve:kbve-app` (legacy kbve.com backend) can get/list/patch/update Deployments cluster-wide through `kbve-kubevirt-manager`, token mounted; patching a kube-system Deployment is node root | lateral.md, edge.md F3 | ✅ |
| C2 | The same pod holds `ARGOCD_AUTH_TOKEN`, almost certainly the admin key; one Application in the open `default` project is cluster-admin | lateral.md | ✅ |
| C3 | Apps in six namespaces connect as `postgres`, storage/realtime as `supabase_admin`; `pg_hba` accepts `0.0.0.0/0` and `::`; no NetworkPolicy; `authenticator` shares the `postgres` password | lateral.md | ✅ hba |
| C4 | 21 deployments hold the shared Supabase JWT secret, every gate among them; it mints `service_role` and forges staff, which passes every kbve-gate | lateral.md, services.md | ✅ |

### High

| # | Finding | Detail | |
| --- | --- | --- | --- |
| H-edge1 | Node IP open from the internet beyond 6443/50000/10250: etcd 2379/2380, trustd 50001, cilium-health 4240; unauthenticated metrics on 9100, 9963, 9964 (9964 lists every internal route) | edge.md F1 | ✅ |
| H-edge2 | Every LoadBalancer Service also answers on its NodePort at the node IP | edge.md F2 | |
| H-graf | Grafana `auth.proxy` trusts `X-WEBAUTH-USER` from any pod, auto-signs-up; its SA reads Secrets cluster-wide | edge.md F4, lateral.md | ✅ config |
| H-net | No NetworkPolicy in 50+ namespaces: Postgres, RabbitMQ (incl. management), ClickHouse, kube API, kubelet reachable from every pod | lateral.md | |
| H-sr | `service_role` key in frontends that do not need it: forum, profile, bbs, memes, ballot | lateral.md | |
| H-chat | IRC nick falls back to user-settable `user_metadata`: account takeover on chat.kbve.com | services.md H4 | ✅ code |
| H-rows | rows re-key by email moves a pre-registered attacker's sessions and password onto the victim's account | services.md H5 | ✅ code |
| H-ref | wallet `/referral/{handle}` credits unauthenticated clicks deduped only by exact IP hash; no cap | services.md H3 | |
| H-secret | ClickHouse `logflare` password committed in plaintext and live | secrets.md | ✅ |

### Medium

Origin bypass with `cf-connecting-ip` trusted by ballot and metrics (wallet
already validates; reuse it); metrics ingest unauthenticated; kbve-gate takes
cookie-authenticated writes and WebSocket upgrades without an Origin check
while injecting upstream credentials; Stripe top-up credits without
`payment_status`; forum image allowlist bypassed by protocol-relative URLs;
rows argon2 on any anonymous service key (DoS); firecracker-ctl trusts
`x-kbve-account-id`; rareicon WebSocket takes 64 MiB before the handshake;
Forgejo `/user/login` and `/api/` ungated with `direct.git` off Cloudflare;
ClickHouse admin unsalted hash in git with `::/0`; `realtime_messages`
readable by every signed-in user; meme authors edit after review and set
counters on insert; `profile.is_blocked_by` answers for any pair of users.

### Low

See the area files: pg_net, `supabase_functions`, `_duroxide` open to
anon/authenticated; RLS off on ungranted inventory/gh/wallet tables;
`forum.is_staff(uuid)` staff oracle; no HSTS and plaintext port 80;
localhost CORS on Supabase; stale `mc`/`irc` routes; Steam CI variables on the
general runner; the `supabase_admin` default privileges in `public` that cause
the grant class.

## Order of work

Each step is one MR (or one console change) with its check in the area file.

| Step | Change | Closes | Who |
| --- | --- | --- | --- |
| 1 | Hetzner Robot firewall on 142.132.206.74: allow 80/443, game, BBS, mail, WireGuard; drop 2379-2380, 4240, 6443, 9100, 9963-9964, 10250, 50000-50001, 30000-32767 | H-edge1, H-edge2, #3 | owner |
| 2 | Scope `kbve-app` to kasm and the VM namespace | C1 | agent |
| 3 | Read-only Argo account for the dashboard; rotate the admin token; scope projects | C2 | agent + owner rotates |
| 4 | Rotate ClickHouse `logflare`; seal script reads env; admin from a k8s secret, networks narrowed | H-secret | agent + owner rotates |
| 5 | Grafana: proxy whitelist to the gate, sidecar to ConfigMaps only, NetworkPolicy | H-graf | agent |
| 6 | chat nick from `kbve_username` only; rows re-key only on a verified email; referral per-account and capped | H-chat, H-rows, H-ref | agent |
| 7 | Second hardening migration: `is_blocked_by` out of served schemas, `is_staff(uuid)`, realtime read-own, pg_net / `supabase_functions` / `_duroxide`, RLS on ungranted tables | db Mediums and Lows | agent + owner applies |
| 8 | NetworkPolicies: database, RabbitMQ, ClickHouse accept their clients only; default-deny in internet-facing namespaces, one at a time | H-net, C3 reach | agent |
| 9 | Per-app non-superuser database roles; separate `authenticator` password; `pg_hba` to the pod CIDR | C3 | agent + owner rotates |
| 10 | `service_role` out of frontends | H-sr | agent |
| 11 | Asymmetric JWT signing (ES256 + JWKS); gates and services verify without the secret; rotate it | C4 | needs its own plan |
| 12 | Retire or rebuild the legacy kbve.com backend (source not in this tree) | C1/C2 root | owner decides |

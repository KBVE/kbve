---
audited: 2026-12-21
status: partial
issues: [150]
---

# platform-upgrades — 2026-11-18

Tracked in [#150](https://gitlab.com/kbve/workspace/-/work_items/150).

What in the platform is behind upstream, what is risky to leave, and the order
to move it in. Read-only survey: live versions from `kubectl`/`talosctl` on
2026-11-18, pins from the tree at `origin/main`, latest from each project's
GitHub releases, Helm repo indexes and endoflife.date the same day. A cell
reading "unknown" was not confirmed, not assumed safe.

Everything runs on one node (`talos-4bn-whr`). "Blast radius" below is
therefore never "one replica": a bad operator or CRD upgrade takes its whole
surface down, and anything that restarts the node takes everything down.

`tools/release-watch` already compares chart and selected pins with upstream
(`tools/release-watch/watch.toml`). It does not cover the Supabase images,
envoy, valkey, buildkit, forgejo's app image, clickhouse-server, Talos'
installer pin or any Dockerfile `FROM`; adding those is item 30.

The tables below are the 2026-11-18 survey. What is open since is in the next
section, and the two that need someone at the cluster or a plan of their own:

- [owner-windows.md](owner-windows.md): Cilium, CNPG, Longhorn, Talos,
  Kubernetes, Supabase images
- [majors.md](majors.md): what each major breaks here and what it waits for

## Recheck, 2026-12-21

Patches proposed as one draft MR each, lowest blast radius first. Every chart
and image was confirmed to exist, and each render was diffed against the live
version's.

| Component | From | To | MR |
|---|---|---|---|
| Reloader chart | 2.2.19 | 2.2.21 | !1372 |
| Crossplane | 2.4.3 | 2.4.4 | !1373 |
| KEDA | 2.21.0 | 2.21.2 | !1374 |
| Security Profiles Operator | v1.1.1 | v1.1.3 | !1375 |
| Multus | v4.3.1 | v4.3.2 | !1376 |
| GitLab runner chart | 0.94.2 | 0.94.6 | !1377 |
| RabbitMQ | 4.4.1 | 4.4.2 | !1378 |
| Valkey (rows) | 9.1.4 | 9.1.5 | !1379 |
| ClickHouse | 26.8.29.10 | 26.8.72.6 | !1380 |
| Forgejo | 15.0.12 | 15.0.14 | !1381 |
| Valkey (shared) | 9.1.3 | 9.1.5 | !1382 |
| cert-manager | v1.21.2 | v1.21.4 | !1383 |
| Envoy Gateway + CRDs | v1.9.3 | v1.9.5 | !1384 |
| Argo CD | v3.5.8 | v3.5.13 | !1386 |

Still open and in neither file:

- Minors: ESO 2.15, Vector 0.64, dbmate 2.38, BuildKit 0.35, CDI 1.67, Agones
  1.63, the ClickHouse operator 0.28 with its CRDs, Cubestore 1.3.
- Base fleet: 22 Dockerfiles start `FROM base-runtime:0.2.2`. The line moves in
  each service's next release; changing it alone rebuilds nothing.
- Toolchain: pnpm 12.14.0, python 3.14.7, and `crates/q/Dockerfile.*-check`,
  which nothing references: delete or bump is the owner's call.
- gluetun's image source, before its next bump.

## Gap legend

**patch** same minor · **minor** · **major** · **sec** release notes name a
CVE/GHSA or a security fix · **EOL** upstream no longer patches it.

## 1. Cluster

| Item | Live | Latest | Gap | Notes |
|---|---|---|---|---|
| Talos | v1.14.5 (`kube/talos/patches/install-image.yaml:10`, `.prototools:36`) | v1.14.6 (2026-11-11) | patch | Linux 6.18.63, Go 1.26.11, masks the SideroLink join token, waits for static pods during CA rotation. 1.14 community support ends at the 1.15.0 release (scheduled ~2026-12-27). Talos 1.14 supports k8s 1.33–1.37. |
| Kubernetes | v1.35.9 (`.prototools:41`) | 1.37.2; 1.36.6; 1.35.10 | 2 minors | **1.35 EOL 2027-02-28** (≈3 months). 1.34 went EOL 2026-10-27. |
| etcd | 3.7.3 | — | — | comes with Talos |
| kubectl pins | 1.35.9 in `.prototools:41`, `services/kubectl/Dockerfile:87`, `kube/kbve/manifests/kbve-wt-selfsigned-cronjob.yaml:86`, `tools/kube-policy/api-versions.txt:1` | — | — | move together with the cluster; `version-sync:check-drift` holds the first three equal. |
| `kube/talos-worker.yaml` | template pins kubelet v1.32.1 (`:25`) and `ghcr.io/siderolabs/installer:v1.8.0` (`:54`) | — | stale | Not applied; the installer image is no longer published at 1.14 (`kube/talos/README.md`). Fix before it is ever used. |

### Talos: how, on this node

The runbook is `kube/talos/README.md` and it is the only safe way:

- Never plain `talosctl upgrade`: the drain cannot finish on one node and
  leaves it cordoned with every pod Pending.
- A graceful reboot deadlocks unmounting Longhorn volumes (40 min on
  1.13.11); always `upgrade --no-reboot`, then `reboot --mode force`.
- Before: etcd snapshot, Longhorn snapshot set, CNPG `Backup` +
  `cnpg.io/hibernation=on`, every Longhorn disk >25% free, CI idle, not
  across Sunday 04:00 (weekly trim).
- After: first boot hung on 1.14.4 and 1.14.5 — Robot hardware reset at ~10
  min is the expected path; resync misscheduled DaemonSets; delete the
  snapshot set next day (and purge, or it holds hundreds of GB).
- ~25 min of Postgres downtime last time (2026-11-03).

### Kubernetes: how, on this node

`talosctl upgrade-k8s`, one minor per hop, no node reboot. Any apiserver
static-pod change can wedge the kubelet volume manager and leave the API down
(seen on the 1.35 hop and on a plain machineconfig patch): if it stalls,
`talosctl service kubelet restart`, wait for `/readyz`, re-run. Scale Agones
fleets to 0 first.

Compatibility for **1.36** (rechecked against the 2026-10-17 note in memory):
KubeVirt 1.9.1, CDI 1.66.1, Agones 1.61, CNPG 1.30, cert-manager 1.21,
Cilium 1.20, KEDA 2.21, ESO 2.14, Envoy Gateway 1.9, Argo CD 3.5,
kube-prometheus-stack 92 all claimed 1.36. **Kyverno 1.19's matrix stopped at
1.35; Kyverno 1.20.0 shipped 2026-11-12** (chart 3.10.0). Its matrix row was
not readable here — confirm it lists 1.36 before the hop. For **1.37**: Agones
1.62 supports 1.34-1.36 (`supported_k8s` in its release-1.62.0 site config), so
this hop waits for a later Agones.

## 2. ArgoCD-managed charts and operator manifests

| Component | Pinned (path:line) | Latest | Gap | Breaking / CVE | Blast radius |
|---|---|---|---|---|---|
| Argo CD | v3.5.5 (`kube/argocd/manifests/kustomization.yaml:6`) | v3.5.8 · v3.6.2 | patch ×3 **sec** · minor | 3.5.8 (2026-11-18): CVE-2026-77299 (regexp2). 3.6.0: DOMPurify CVE-2026-49978, deprecates `--signature-keys`. | GitOps for everything; an argo outage freezes deploys but not workloads. |
| cert-manager | v1.21.2 (`kube/cert-manager/manifests/kustomization.yaml:6`) | v1.21.3 (2026-10-23) | patch **sec** | Drops the compromised eMudhra root, Go CVE-2026-111943, fixes ACME ARI renewal loop, stops copying a private key from a Secret the Certificate does not own. Upstream: "All users should upgrade." | Every TLS issuance. See the 5b3698fa dependency below. |
| Cilium | 1.20.4 (`kube/cilium/application.yaml:19`) | 1.20.5 (2026-11-17) | patch | Bugfixes only (LB map leak, DNS proxy race). | CNI: a bad rollout is a full network outage on the only node. |
| Envoy Gateway (+ CRDs) | v1.9.3 (`kube/envoy-gateway/application.yaml:23`, `kube/envoy-gateway-crds/application.yaml:20`) | v1.9.4 · v1.10.0 | patch · minor | 1.10.0 carries a breaking change for local dynamic-module path validation and Envoy CVE-2026-35189 guidance. Whether 1.10 needs Gateway API 1.7: unknown. | All public ingress. |
| Envoy proxy (raw) | distroless-v1.39.6 (`kube/envoy-gateway/manifests/gatewayclass.yaml:18`, `kube/headscale/manifests/edge.yaml:49`, `kube/supabase-gateway/manifests/gateway.yaml:19`) | 1.39.6 · 1.40.2 | current on 1.39 | 1.40.0 fixed six CVEs (CVE-2026-73511..73548); 1.39.x got its backports. Move to 1.40 with EG 1.10. | Edge, headscale, Supabase gateway. |
| Gateway API CRDs | v1.6.3 (`kube/gateway-api/application.yaml:19`) | v1.7.0 | minor | HTTPRoute retries to Standard. `prune: false`, `Replace=true`. | CRDs under every route. |
| Kyverno | chart 3.9.2 / v1.19.2 (`kube/kyverno/application.yaml:20`) | 3.10.0 / v1.20.0 (2026-11-12) | minor **sec** | Go + x/net CVEs (CVE-2026-50163, -56853, -46600, -78669, -111943). Removes kyverno-json and `json scan` CLI; deprecation warnings on legacy CRD versions. Our policies are already `policies.kyverno.io/v1`. **Gate for kube 1.36.** | Admission: a broken webhook blocks pod creation cluster-wide. |
| Longhorn | 1.12.1 (`kube/storage/application.yaml:22`) | 1.12.2 (2026-11-09) · 1.13.0 (2026-09-29) | patch · minor | 1.12.2 contains V2-engine fixes 1.13.0 lacks; upstream says go 1.12.2 → 1.13.1+, not to 1.13.0. 1.13.0 "Breaking Changes" is node-cleanup semantics. Watch the SSA conversion-webhook trap seen on 1.10. | Every PVC; no backup target outside Postgres. |
| CloudNativePG operator | chart 0.29.1 (`kube/cnpg/application.yaml:19`), image 1.30.1 (`kube/cnpg/manifests/values.yaml:8`) | chart 0.29.2 / 1.30.2 (2026-11-17) | patch | Operator now needs `delete` on `leases` (chart supplies it). Default operand 18.7. PG 14 dropped (n/a). | Postgres control plane. **Restarts every instance in place, primary included** (1.30.1 → 1.30.2 on 2026-11-19: pushed the new instance manager, each postgres container exited and came back; primary down ~3 s, no switchover). |
| barman-cloud plugin | v0.15.1 (`kube/cnpg/plugins/barman-cloud-plugin.yaml:1029`) | v0.16.0 | minor | unknown | WAL archive / backups — verify a `Backup` after. |
| Altinity ClickHouse operator (+ CRDs) | 0.27.4 (`kube/clickhouse-operator/application.yaml:20`) | 0.27.4 | current | — | — |
| RabbitMQ operator / broker | 2.23.3 (`kube/rabbitmq/manifests/cluster-operator.yaml:5998`) / 4.4.1 (`rabbitmq-cluster.yaml:11`) | 2.23.3 / 4.4.1 | current | done 2026-11-18 | — |
| External Secrets | 2.14.0 (`kube/external-secrets/application.yaml:21`) | 2.15.0 | minor | unknown | Secret sync; ESO down = no rotation, existing Secrets stay. |
| Sealed Secrets | chart 2.22.0 (`kube/sealed-secrets/application.yaml:22`) | 2.22.0 | current | — | — |
| kube-prometheus-stack | 92.16.1 (`kube/monitoring/application.yaml:20`) | 93.4.1 | **major** | 92→93: Prometheus Operator 0.95; ClusterRole gains `alertmanagerconfigs/status`, loses `delete` on pods; CRDs move. | Monitoring only. |
| Windmill | chart 4.0.303 (`kube/windmill/application.yaml:22`), app 1.854.2 | 4.0.324 / 1.877.0 | patch (chart), 23 app minors | unknown; Windmill runs DB migrations on start | Workflows; Postgres schema. The CLI follows the server (`services/windmill/tools/wmill.mjs`); after an upgrade, run a `windmill-plan` and read it. |
| Forgejo chart | 13.0.1 (`kube/forgejo/application.yaml:20`) | 17.3.2 | **4 majors** | unknown — read each major's notes | Git mirror / OAuth. |
| Forgejo app | 15.0.11 (`kube/forgejo/application.yaml:29`, oauth job `kube/forgejo/manifests/forgejo-oauth-config-job.yaml:52`) | 15.0.12 (2026-11-18) · 17.0.2 | patch **sec** · 2 majors | 15.0.12: SSH-key lookup by `LIKE` (exploitable on SQLite; we are on Postgres), unverified email made primary via POST (matters if Forgejo is an OAuth source), commit header parsing, x/net, brotli. | Git service. |
| Valkey chart | 0.12.1 (`kube/valkey/application.yaml:20`) → image 9.1.3 | chart 1.0.0 · image 9.1.4 | major (chart) · patch **sec** | 9.1.4: CVE-2026-130822 use-after-free in client eviction, only with `maxmemory-clients` set (not set in-tree). | Shared cache. |
| KEDA | 2.21.0 (`kube/keda/application.yaml:19`) | 2.21.1 | patch | unknown | Autoscaling only. |
| Agones | 1.62.0 (`kube/agones/application.yaml:19`) | 1.62.0 | current | 1.61→1.62: no CRD or template change; `maxSurge`/`maxUnavailable` need a `%` (ours have it); CountsAndLists always on | All game servers. |
| Crossplane | 2.4.3 (`kube/crossplane/application.yaml:19`) | 2.4.3 | current | — | — |
| KubeVirt | v1.9.1 (`kube/kubevirt/manifests/kubevirt-operator.yaml:8693`) | v1.10.0 (2026-11-18) | minor **sec** | CVE-2026-13318: SSRF in virt-api port-forward (malicious guest agent redirects virtctl port-forward/ssh). No 1.9.x backport. Breaking: `MigrationStallDetection` FG must be off; VirtualMachineBackup status fields removed; slirp plugin image removed. | Windows runner VM + guacamole. |
| CDI | v1.66.1 (`kube/cdi/manifests/cdi-operator.yaml:5765`) | v1.66.1 | current | — | — |
| Reloader | 2.2.19 (`kube/reloader/application.yaml:18`) | 2.2.20 | patch | unknown | Restarts on secret change. |
| Vector | 0.61.0 (`kube/vector/manifests/vector-daemonset.yaml:30`) | 0.62.0 | minor | unknown | Log shipping to ClickHouse. |
| GitLab runner | 0.94.2 (`kube/gitlab/runners/application.yaml:37`, `kube/gitlab/runners-deploy/application.yaml:26`) | 0.94.3 | patch | unknown | CI. |
| Cube / Cubestore | cube 3.3.0 (`kube/cube/application.yaml:29`), cubestore 1.2.0 (`:21`), image v1.6.76 (`kube/cube/manifests/cube-values.yaml:72`) | 4.0.0 / 1.3.0 / v1.8.28 | major · minor · 2 minors | unknown | Analytics only. |
| Security Profiles Operator | v1.1.1 (`kube/security-profiles-operator/application.yaml:20`) | v1.1.2 | patch | unknown | seccomp profiles on workloads. |
| headscale-operator | chart 0.5.1 (`kube/headscale-operator/application.yaml:23`), runs v0.6.1 | latest app v0.6.1 | chart latest unknown | — | VPN control plane. |
| Multus | v4.3.1 (`kube/multus/manifests/multus-daemonset.yaml:167`) | v4.3.2 | patch | unknown | Secondary nets (KubeVirt, firecracker). Keep its 2Gi limit. |
| CoreDNS | v1.15.0 (`kube/coredns/manifests/deployment.yaml:47`) | v1.15.0 | current | — | — |
| snapshot-controller | v8.7.0 | v8.7.0 | current | — | — |

## 3. Operator-managed and raw images

| Image | Pinned (path:line) | Latest | Gap | Notes |
|---|---|---|---|---|
| Postgres (kilobase) | `kilobase:17.11.0.004-1` (`kube/kilobase/manifests/postgres-cluster.yaml:29`) built `FROM supabase/postgres:17.11.0.004` (`services/kilobase/Dockerfile:13`) | supabase/postgres 17.12.0.001; PG 17.12 | patch **sec** | CNPG 1.30.2 notes: 18.7/17.12/16.16/15.20 "fix several CVEs" (the 2026-11 out-of-band release). Rebuild kilobase on 17.12.0.001, then bump `imageName`. |
| Postgres (restore test) | `kilobase:17.6.1.178-1` (`kube/kilobase/manifests/backup-restore-test.yaml:117`) | — | stale | A restore test on a different minor than prod proves less than it looks. |
| Postgres client images | `postgres:17.10-alpine` (`kube/kilobase/manifests/supabase-advisor.yaml:104`), floating `postgres:17-alpine` (`kube/rows/tenants/base/seed-job.yaml:43`) | 17.12 | patch | client-only |
| pgbouncer | 1.26.1 (`kube/kilobase/manifests/pooler.yaml:29`) | unknown | — | |
| gotrue | v2.197.0 (`kube/auth/manifests/supabase-gotrue-auth.yaml:26`) | v2.198.0 | minor | unknown; auth migrations run on start |
| PostgREST | v16.5 (`kube/postgrest/manifests/postgrest-deployment.yaml:27`) | v16.6 | minor | unknown |
| realtime | v2.144.4 (`kube/realtime/manifests/realtime-statefulset.yaml:27`) | v2.172.1 | 28 minors | unknown; ships several releases a day |
| storage-api | v1.84.23 (`kube/storage-api/manifests/storage-api-deployment.yaml:34`) | v1.97.2 | 13 minors | unknown; runs storage-schema migrations on start |
| studio | 2026.10.26 (`kube/studio/manifests/supabase-studio-dashboard.yaml:29`) | 2026.11.16 | — | staff-only UI |
| edge-runtime | v1.77.8 (`services/functions/deno/Dockerfile:39`, `Dockerfile.dev:1`) | v1.79.2 | 2 minors | `.prototools:20` deno 2.1.4 must move with it (checked against the runtime's own `deno --version`). |
| imgproxy | not deployed | v4.0.24 | — | `IMGPROXY_URL=http://imgproxy:5001` points at nothing; `ENABLE_IMAGE_TRANSFORMATION=false` (`storage-api-deployment.yaml:93-96`). Nothing to upgrade; drop the dangling URL or deploy it. |
| ClickHouse server/keeper | 26.8.29.10 (`kube/clickhouse/manifests/clickhouse-installation.yaml:53`, `clickhouse-keeper.yaml:27`) | 26.8.40.7 (26.8 LTS) · 26.9 | patch | Stay on the 26.8 LTS line (EOL 2027-08-27). |
| Valkey (rows) | 9.1.2-alpine (`kube/rows/manifests/valkey.yaml:34`) | 9.1.4 | patch **sec** | Missing both 9.1.3 (GHSA-f4q9-j22m-xqq9) and 9.1.4 (CVE-2026-130822). |
| BuildKit | v0.34.1 (`kube/buildkit/manifests/buildkitd.yaml:93,139`) | v0.34.2 · v0.35.0 | patch **sec** | 0.34.2: GHSA-w26x-xg27-7qjc — a client with control-API access can set xattrs outside the state dir (host privilege); GHSA-2fqp-xg6f-v7gj daemon panic. Every CI job is such a client. |
| Stalwart | v1.1.1 (`kube/stalwart/manifests/deployment.yaml:42`) | v1.1.1 | current | |
| Ergo | v2.19.2 (`kube/irc/manifests/ergo-deployment.yaml:42`) | v2.19.2 | current | |
| Headscale | v0.29.7 (`kube/headscale/manifests/headscale.yaml:17`) | v0.29.7 | current | |
| Guacamole | 1.5.5 (`kube/kubevirt/guacamole/deployment.yaml:23,98`) | 1.6.0 | minor | Guacamole 1.6.0 has been out since mid-2025; CVEs fixed in it: unknown here. |
| gluetun | v3.41.3 (`kube/reel/manifests/reel.yaml:37`, kasm, firecracker-net) | unknown | — | GitHub repo now redirects to another owner — confirm the image source before the next bump. |
| dbmate | 2.37.0 (`kube/kilobase/templates/dbmate-runner-job.yaml:94`) | 2.38.1 | minor | |
| alpine / busybox / curl / python (jobs) | alpine 3.24, busybox 1.38, curl 8.23.0, `python:3.14-alpine` floating | — | current | |
| pause | 3.10 (`kube/gitlab/runners/manifests/rust-cache-holder.yaml:38`) | unknown | — | |

## 4. Build base images and toolchains

| Item | Pinned (path:line) | Latest | Gap | Notes |
|---|---|---|---|---|
| Node | 24.22.1 (`.prototools:8`, `docker/base/Dockerfile:98`) | 24.22.3 (security); 26.13.1 Active LTS since 2026-10-28 | patch **sec** | 24 is maintenance LTS to 2028-04-30. Move to 26 deliberately, not now. |
| Node 22 | 22.23.4 (`services/postgres-meta/Dockerfile:7,17`) | 22.23.5 (security) | patch **sec** · EOL 2027-04-30 | Only postgres-meta; move it to 24. |
| pnpm | 12.14.0 (`.prototools:11`, `package.json:6`, `docker/base/Dockerfile:99`) | 12.21.0 | minor | three pins move together |
| moon | 2.6.8 (`.prototools:12`) | 2.6.8 | — | |
| Rust | 1.99.1 (`.prototools:24`, `rust-toolchain.toml`, `docker/base/Dockerfile:41`, `services/kilobase/Dockerfile:16`) | 1.100.0 | minor | New lints break `clippy -D warnings`; own commit. |
| Rust (crates/q checks) | `rust:1.88-bookworm` (`crates/q/Dockerfile.linux-check:1`, `.wasm-check:1`, `.windows-check:1`) | 1.99 to match the workspace | 11 minors behind the pin | Checks run on a compiler the workspace does not use. |
| uv | 0.11.29 (`.prototools:30`, `uv.toml`) | 0.13.9 | 2 minors (0.x: breaking allowed) | read uv changelog first |
| deno | 2.1.4 (`.prototools:20`) | 2.9.8 | — | intentionally tied to edge-runtime; not a lag to fix alone. |
| base image | `docker/base/version.toml` = 0.2.3; ~45 Dockerfiles still `FROM base-builder/base-runtime:0.2.2`, 5 on 0.2.3 | 0.2.3 | patch | Mixed fleet; roll 0.2.2 users forward. |
| Debian bookworm | `rust:1.99.1-bookworm`, `postgres:17.11-bookworm` (`services/kilobase/Dockerfile:16`, `Dockerfile.test:18,20`) | trixie | — | Debian 12 left regular security support 2026-07-11 (LTS to 2028-06-30). |
| alpine 3.21 | `services/firecracker/rootfs/node-web/Dockerfile:6` (+ `busybox:1.37-musl` `:36`) | 3.24 | **EOL 2026-11-01** | Only Alpine branch in-tree that is past EOL. |
| python | `python:3.14.7-slim` (`services/graph/Dockerfile:5`, `tools/release-watch/ci.yml`) | 3.14.10 | patch | |
| ubuntu | 24.04 | 26.04 LTS | — | 24.04 supported; no action. |

## 5. Dependencies between upgrades

- **cert-manager × 5b3698fa.** Today's change set `privateKey.rotationPolicy:
  Never` on `internal-ca` (`kube/cert-manager/manifests/cluster-issuer.yaml:156`).
  Its first issuance under that policy is the scheduled renewal at
  **2026-11-24 01:44Z**. Let that renewal happen and verify the key did not
  change (and argocd-server-tls / kbve-internal-ca-tls still chain) before
  moving cert-manager to 1.21.3, so a renewal surprise has one cause.
- **Kyverno 1.20 → Kubernetes 1.36.** Then 1.36 → 1.37 waits for an
  Agones that lists 1.37 (1.62 stops at 1.36).
- **Talos before or apart from Kubernetes.** Never in the same window: a
  forced reboot and an apiserver static-pod change each can strand the node
  on their own.
- **Talos 1.15 before kube 1.38** (1.14 tops out at 1.37) and before 1.14
  community support ends.
- **CNPG operator 1.30.2 → Postgres 17.12.** Operator first; then a kilobase
  image rebuilt on `supabase/postgres:17.12.0.001` and an `imageName` bump,
  which CNPG rolls replica-first with a switchover. Known trap: an image
  change plus a new preload library leaves the demoted primary crash-looping
  on the old image — delete that pod.
- **Barman plugin → verify a backup** before any Postgres change relies on it.
- **Envoy Gateway 1.10 ↔ envoy 1.40 ↔ Gateway API 1.7.** The raw envoy pin
  overrides EG's default, so a 1.10 bump must also move the three envoy
  pins; Gateway API CRDs first if EG 1.10 needs them (unknown).
- **Supabase images ↔ Postgres.** gotrue, storage-api and realtime migrate
  their own schemas on start; take a fresh barman backup first and bump one
  at a time.
- **edge-runtime ↔ deno pin.** Same commit, per `.prototools:13-19`.
- **Kubernetes ↔ kubectl pins.** Four files (section 1).
- **Longhorn 1.12.2 before 1.13.x**, and 1.13.1+ rather than 1.13.0.

## 6. Order

### A. Security, now (each its own small commit; none restarts the node)

| # | Change | Why first | Risk |
|---|---|---|---|
| 1 | BuildKit v0.34.1 → v0.34.2 | host-privilege xattr escape reachable by any CI job | CI only; wait for idle |
| 2 | Argo CD v3.5.5 → v3.5.8 | CVE fix, same minor | Argo only |
| 3 | Valkey rows 9.1.2 → 9.1.4; valkey chart image → 9.1.4 (keep chart 0.12.1) | two security releases missed | cache flush on restart |
| 4 | Forgejo app 15.0.11 → 15.0.12 (both image pins) | auth/email fixes | git service blip |
| 5 | Kyverno chart 3.9.2 → 3.10.0 (v1.20.0) | CVE batch, and gate for item 14 | admission webhook — watch `kubectl get validatingwebhookconfigurations`, have the chart revert ready |
| 6 | CNPG chart 0.29.2 / operator 1.30.2, then barman plugin 0.16.0, then a test `Backup` | prerequisite for 7 | **done 2026-11-19**: operator (~3 s primary restart), plugin 0.16.0 (rolled the pods, one switchover), test `Backup` completed. The 0.29.2 sync wiped the webhook caBundle; fixed with ignoreDifferences (0fe20f805) |
| 7 | Postgres 17.11 → 17.12 (kilobase rebuild + `imageName`) | PG CVE release | **done 2026-11-19** (d64fc2d87): `17.12.0.001-2`, every prod extension version and preload library checked on a local container first; 2.5 min roll, primary now supabase-cluster-2 |
| 8 | cert-manager 1.21.2 → 1.21.3 **after 2026-11-24 01:44Z** renewal is verified | upstream "all users should upgrade" | issuance |
| 9 | KubeVirt 1.9.1 → 1.10.0 | only fix for CVE-2026-13318 | **done 2026-11-19**: VM was stopped; firmware UUID pinned in git (removed name-based UUID); the virt-handler `--client-cert-file` patch had to go (flag renamed, virt-handler exited) |
| 10 | Node 24.22.3 / 22.23.5 in `.prototools`, base Dockerfile, postgres-meta | security releases | **done 2026-11-19**: .prototools/moon 24.22.3; base-builder 0.2.5 (0.2.4 half-published) and 57 builder refs moved; postgres-meta 0.1.1 on 22.23.5 live; base-runtime 0.2.5 still to cut (Ubuntu archive unreachable that day), runtime refs stay 0.2.2 |
| 11 | alpine 3.21 → 3.24 in firecracker node-web rootfs | EOL | **done 2026-11-19**: node-web 0.1.2 on Alpine 3.24 / Node 24.22.3, staged and smoke-tested in a real VM |

### B. Low-risk patches, batched by blast radius

| # | Batch | Items |
|---|---|---|
| 12 | Talos window (runbook, own night) | Talos 1.14.5 → 1.14.6; fix `kube/talos-worker.yaml` in the same change |
| 13 | Cluster add-ons | Cilium 1.20.5 (alone, it is the CNI) · Envoy Gateway 1.9.4 · Reloader 2.2.20 · KEDA 2.21.1 · Multus 4.3.2 · SPO 1.1.2 · GitLab runner 0.94.3 |
| 14 | Kubernetes 1.35.9 → 1.36.6 | **done 2026-11-19** (#48): kubelet wedged on the apiserver step again; kubelet restart, re-run, done. API down ~5.5 min, no workload restarts |
| 15 | Storage | Longhorn 1.12.1 → 1.12.2 (not in the Talos window) |
| 16 | Data | ClickHouse 26.8.29.10 → 26.8.40.x (stay on LTS) · Vector 0.62 · ESO 2.15 · dbmate 2.38 |
| 17 | Toolchain | moon 2.6.5 · pnpm 12.21 (3 pins) · python 3.14.10 · roll the 0.2.2 base fleet to the current base · crates/q checks onto the workspace Rust |
| 18 | Supabase, one per commit with a fresh backup | PostgREST 16.6 · gotrue 2.198 · studio · storage-api 1.97 · realtime 2.172 · edge-runtime 1.79 + deno pin |

### C. Majors and minors that each need their own plan

| # | Change | What the plan must answer |
|---|---|---|
| 19 | Kubernetes 1.36 → 1.37 | an Agones that lists 1.37 (1.62 stops at 1.36); before 1.36 EOL 2027-06-28 |
| 20 | Talos 1.14 → 1.15 | after 1.15.0 ships (~2026-12-27); before 1.14 support lapses |
| 21 | Longhorn 1.12.2 → 1.13.1+ | node-cleanup change, CRD conversion (SSA trap), snapshot first |
| 22 | Envoy Gateway 1.10 + envoy 1.40 + Gateway API 1.7 | dynamic-module breaking change; CRD order |
| 23 | Argo CD 3.6 | upgrade notes 3.5→3.6; `--signature-keys` deprecation |
| 24 | kube-prometheus-stack 92 → 93 | CRD move (Argo SSA), operator RBAC change |
| 25 | Forgejo chart 13 → 17, app 15 → 17 | four chart majors; Forgejo 16/17 migrations; 15's support window |
| 26 | Valkey chart 0.12 → 1.0 | values schema changes (unknown) |
| 27 | Rust 1.100, uv 0.13, Node 26 | new clippy lints; uv breaking changes; Node 26 across base + every web build |
| 28 | Cube chart 4.0 / cube 1.8 | analytics only, lowest priority |
| 29 | Debian bookworm → trixie bases; Windmill 23 app minors; Guacamole 1.6 | per-service |
| 30 | Extend `tools/release-watch/watch.toml` | Supabase images, envoy, valkey, buildkit, forgejo app, clickhouse-server, Talos installer, Dockerfile `FROM`s — the items in this page it could not see |

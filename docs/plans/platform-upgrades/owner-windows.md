# Owner windows — 2026-12-21

The upgrades an agent does not land: each restarts Postgres, the node, the
network or every volume. One window each, in this order, never two in a night.
Versions were checked to exist on 2026-12-21; re-check with
`moon run release-watch:check` before starting.

Every window: CI idle, clear of Sunday 04:00 (the weekly trim), wg0 up.

| # | Window | Length | What goes down |
|---|---|---|---|
| 1 | Cilium 1.20.4 -> 1.20.6 | 30 min | new connections while the agent restarts; all traffic if it does not come back |
| 2 | CNPG operator 1.30.2 -> 1.30.3 | 30 min | Postgres primary, about 3 s last time |
| 3 | Longhorn 1.12.1 -> 1.12.2 | 1 h, then a quiet day | nothing expected; every volume is exposed |
| 4 | Talos 1.14.5 -> 1.14.8 | 2 h | everything; Postgres was down about 25 min last time |
| 5 | Kubernetes 1.36.6 -> 1.36.8 | 1 h | the API, about 5.5 min last time; workloads keep running |
| 6 | Supabase images, one a night | 30 min each | the one service |

## 1. Cilium 1.20.6

Fixes a restart that could prune load-balancer state before restoring it, and
two services sharing one id after a restart. Rendered with our values, only the
images, their digests and one operator toleration change.

1. Keep a shell on the node path that does not need the cluster network:
   `talosctl -n 10.10.0.1 version` over wg0.
2. Set `targetRevision: 1.20.6` in `kube/cilium/application.yaml`, push.
3. `kubectl -n kube-system rollout status ds/cilium ds/cilium-envoy`, then
   `kubectl -n kube-system exec ds/cilium -- cilium status --brief`.
4. Check kbve.com, a game server's UDP port and `kubectl get gateways -A`.

Back out: revert the commit. If Argo cannot reach the API, apply the 1.20.4
render by hand from the machine holding wg0.

## 2. CNPG operator 1.30.3

GHSA-725c-v6f3-3fwv (password verifiers in import logs) and several failover
fixes. The operator replaces the instance manager in every Postgres container,
so all three restart. No chart ships 1.30.3 (0.29.2 is 1.30.2, 0.30.0 is
1.31.0), and `kube/cnpg/manifests/values.yaml` warns that an image past its
chart can lack RBAC: upstream's `config/rbac/role.yaml` is identical in both
tags, so this one does not.

1. A `Backup` of `supabase-cluster` completes (command in
   [the Talos runbook](../../../kube/talos/README.md#in-the-window)).
2. Set `tag: '1.30.3'` in `kube/cnpg/manifests/values.yaml`, push.
3. `kubectl -n kilobase get cluster supabase-cluster -w` until 3/3 healthy.
4. The webhook still has its caBundle (0fe20f805), and a second `Backup`
   completes.

Back out: revert; it restarts the instances once more.

## 3. Longhorn 1.12.2

Also the required step before 1.13.1. All 35 volumes are on the V1 engine, so
the V2 upgrade warnings in its notes do not apply. On 2026-12-21 both disks had
over 55% free. Not in the Talos night, and not with the `storageReserved` change
in #148.

1. Every volume healthy, every disk over 25% free, a snapshot set taken
   ([runbook](../../../kube/talos/README.md#before-the-window)).
2. Set `targetRevision: 1.12.2` in `kube/storage/application.yaml`, push.
3. Watch `kubectl -n longhorn-system get volumes.longhorn.io`. Engines follow
   one at a time by themselves (`concurrentAutomaticEngineUpgradePerNodeLimit`).
4. Next day: no volume left on the old engine image, then delete and purge the
   snapshot set.

Back out: Longhorn does not support a downgrade. Fix forward.

## 4. Talos 1.14.8

Follow [the runbook](../../../kube/talos/README.md) with `V=v1.14.8`; the
factory image for our schematic exists. It brings Linux 6.18.67, etcd 3.7.4,
containerd 2.3.8 and runc 1.5.3. Expect the first boot to hang and to need the
Robot reset.

In the same change: `.prototools` `talosctl`, `patches/install-image.yaml`, the
runbook's version table, and the installer in `kube/talos-worker.yaml`, which
must become the factory image together with the `talos-installer` pattern in
`tools/release-watch/watch.toml`.

1.14 community support ends when 1.15.0 ships, planned for about 2026-12-27.

## 5. Kubernetes 1.36.8

1. Scale the Agones fleets to 0 and take an etcd snapshot.
2. `talosctl -n 10.10.0.1 upgrade-k8s --to 1.36.8 --dry-run`: no CoreDNS object
   may appear (`kube/talos/patches/coredns-disabled.yaml`). Then without
   `--dry-run`.
3. If it stalls on an apiserver step, as on both past hops:
   `talosctl -n 10.10.0.1 service kubelet restart`, wait for `/readyz`, re-run.
4. Move the kubectl pins with it: `.prototools`,
   `services/kubectl/Dockerfile`, `kbve-wt-selfsigned-cronjob.yaml`,
   `kube/talos-worker.yaml`, the runbook table, and regenerate
   `tools/kube-policy/api-versions.txt`.

## 6. Supabase images

gotrue, storage-api and realtime migrate their own schemas on start, and a
migration is not undone by reverting an image. One per night, each after a
completed `Backup`, smallest gap first.

| Image | Now | Latest 2026-12-21 |
|---|---|---|
| PostgREST (no migrations) | v16.5 | v16.8; move `kube/postgrest/e2e` with it |
| gotrue | v2.199.0 | v2.200.0; also in `sql-drift-replica.yaml` |
| storage-api | v1.84.23 | v1.112.26 |
| realtime | v2.144.4 | v2.193.3 |

studio and edge-runtime (with its deno pin) hold no schema and can follow as
ordinary releases.

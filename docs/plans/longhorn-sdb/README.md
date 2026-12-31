---
audited: 2026-11-26
status: partial
issues: [148]
---

# Longhorn sdb — keep the dedicated disk from ever filling

Tracked in [#148](https://gitlab.com/kbve/workspace/-/work_items/148).

A full sdb faults every Longhorn volume on it (see `kube/talos/README.md`), and
this node has no backup target, so the disk filling is an outage with no
restore. This plan makes that impossible by construction, and visible long
before it could happen.

## Where it stands (2026-11-12)

| Disk                        | Path                    | Tags             | Max   | Scheduled | Actually used | Reserved |
| --------------------------- | ----------------------- | ---------------- | ----- | --------- | ------------- | -------- |
| `sdb-longhorn`              | `/var/mnt/longhorn-sdb` | ssd, dedicated   | 893.8 | 879.5     | ~463 (52%)    | 0        |
| `default-disk-080500000000` | `/var/lib/longhorn`     | primary          | 891.8 | 211.0     | ~290          | 267.5    |

GiB. "Scheduled" is the sum of volume sizes, not data. Settings:
`storageOverProvisioningPercentage: 200`, `storageMinimalAvailablePercentage: 25`.

Largest on sdb (size / actual):

| Volume                                  | Size | Actual | Class         | Note                                                    |
| --------------------------------------- | ---- | ------ | ------------- | ------------------------------------------------------- |
| angelscript/windows-builder-rootdisk    | 300  | 184    | `longhorn`    | the live `windows,ue5` runner's disk; see 3.1          |
| arc-runners/buildkitd-cache             | 150  | 133    | `longhorn-sdb`| 49.5 in the fs; GC keeps 60GB; 35.5 in `purge-base-202610310021`, marked removed |
| gitlab-ci/gitlab-rust-cache             | 60   | 26     | `longhorn-sdb`|                                                         |
| clickhouse data                         | 50   | 36     | `longhorn-sdb`| real growth                                             |
| valkey                                  | 32   | 30.5   | `longhorn-sdb`| 2.8 in the fs; rewrites refill between Sunday trims     |

Why it is not urgent: actual use is half the disk, and every volume except
snapshots is bounded by its size. Why it is a problem: the bounds add up to
98% of the disk, snapshots sit on top of that unbounded, and nothing alerts.

## Status

| Step | State |
| ---- | ----- |
| 1. Scrape + alerts, L7 `GET /metrics` only | done 11-12 (f7dd44bf); target up, API/DELETE from Prometheus answer 403 |
| 2a. Over-provisioning 200 → 100 | done 11-12 (7ac045bb); both disks still Schedulable |
| 2b. sdb `storageReserved` ~90G | waits on 3.1 or 3.3: sdb is at 879 of 893 promised, a reserve now puts it past budget and a faulted replica could not be salvaged there |
| 3.2 buildkitd-cache | done 11-13 (925c3bd9): recreated as `buildkitd-cache-local`, 100G on `longhorn-sdb-local` (strict-local); ~45G headroom over gc's 50GB ceiling |
| 3.1 windows-builder-rootdisk | owner: it is the live `windows,ue5` GitLab runner's disk, so stay, move or shrink is their call; its removed `expand-*` snapshot (~20G on 11-26) purges only when it attaches |
| 3.3 reel-data, ows-server-build | owner: sized for growth (media store; chuckrpg dedicated-server binaries); shrink only on their call |
| 3.4 runbook | done: `kube/talos/README.md` deletes the helper and notes the remount |
| 3.4 removed-snapshot check | `LonghornSnapshotRemovedStale`, fed by kube-state-metrics (`customResourceState` in `kube/monitoring/manifests/values.yaml`); on 12-24 it matches `expand-322122547200`, `purge-base-202611022113` and `rabbitmq-pre-4-4` |
| 4. Default class to sdb | waits on 2b: with no sdb budget, new default PVCs would sit Pending |

sdb after 11-13: 829 of 893 scheduled (was 879), 560G available.

## What goes wrong today

1. **Nobody would see it coming.** No ServiceMonitor scrapes Longhorn and no
   PrometheusRule mentions it. `longhorn-control-plane` would drop a scrape
   from `monitoring` anyway.
2. **The budget is a promise of 200%.** Over-provisioning lets sizes add up to
   twice the disk, so "scheduled" stops meaning anything; the only stop is the
   25% free floor, which looks at actual use, i.e. after the fact.
3. **The default class picks any disk.** `longhorn` has no `diskSelector`, so
   25 volumes, including the 300G VM disk, land wherever the scheduler finds
   room. Which disk a volume ends up on is an accident.
4. **Snapshots outlive their purpose.** A removed snapshot whose child is the
   volume head cannot be purged; the 10-05 and 10-17 sets each held ~300G for
   weeks, and the 10-31 `purge-base` helper still holds 35.5G on buildkit.
5. **Volumes are sized by guess.** Several 50G volumes hold 1–4G
   (ows-server-build, reel, angelscript builder-shared). Longhorn cannot
   shrink a volume, so the guess is permanent until the PVC is recreated.

## Plan

Each phase lands on its own; 1 first because every later step is judged by it.

### 1. See it

- `ServiceMonitor` for `longhorn-backend:9500/metrics` in `longhorn-system`,
  labelled `release: monitoring` (unlabelled monitors never load).
- Admit Prometheus to longhorn-manager with an **L7 rule**: in
  `longhorn-control-plane`, from `monitoring` pods
  `app.kubernetes.io/name: prometheus`, port 9500, HTTP `GET /metrics` only.
  9500 is the unauthenticated API as well, so a port-level rule would hand
  Prometheus delete rights over every volume.
- `PrometheusRule` (`release: monitoring`):
  - `LonghornDiskUsageHigh` — `longhorn_disk_usage_bytes / longhorn_disk_capacity_bytes > 0.70` for 30m, warning; `> 0.80` critical.
  - `LonghornOverCommitted` — `longhorn_node_storage_scheduled_bytes / (longhorn_node_storage_capacity_bytes - longhorn_node_storage_reservation_bytes) > 1`, warning. Longhorn exports scheduled bytes per node only, not per disk (checked against a live scrape), so this sees both disks summed; phase 2's setting is what holds sdb on its own.
  - `LonghornVolumeNotHealthy` — `longhorn_volume_robustness` degraded/faulted for 10m.
  - `LonghornVolumeBloated` — `longhorn_volume_actual_size_bytes` over 1.5× `kubelet_volume_stats_used_bytes` (joined by PVC) for 3d: trim not reclaiming, or a snapshot pinned.

Done when the alerts load in Prometheus and a test rule fires through to where
alerts go today.

### 2. Make over-commit impossible

- `storageOverProvisioningPercentage: 200 → 100` in
  `kube/storage/manifests/values.yaml`. The sum of sizes on a disk can then
  never pass capacity − reserved; a new volume that would breach it stays
  unscheduled instead of quietly filling the disk later. sdb is at 879.5 of
  893.8 today, so this holds as is but leaves 14G headroom — do it after
  phase 3 frees room, or new sdb volumes stop scheduling.
- Give sdb `storageReserved` of ~10% (90G) in
  `kube/longhorn/patches/node-disk-sdb.yaml`: room for snapshots, which the
  size budget does not count.
- Lower `storageMinimalAvailablePercentage` is **not** the lever; it is the
  emergency valve the Talos runbook lowers to salvage, keep it at 25.

### 3. Free what is wasted

In order of size, each its own change:

1. **windows-builder-rootdisk (300G)** — the disk of the angelscript kubevirt
   VM, which is the live `windows,ue5` GitLab runner (`kube/gitlab/system/seal.sh`),
   so it cannot simply be retired. Stay, move to the system disk (an outage)
   or shrink (a Windows partition shrink plus a clone). Owner decision.
2. **buildkitd-cache** — recreate at 90G (GC keeps 60GB, plus headroom). It is
   a cache: losing it costs one cold build. Removes the pinned `purge-base`
   snapshot with it. Frees ~60G of budget, ~80G of disk.
3. **Oversized idle volumes** — ows-server-build, reel-data, angelscript
   builder-shared at 50G each holding ≤4G: recreate at 10–20G where the owner
   agrees; data copied with a one-shot pod. ows-server-build is not a runner
   volume: it is the chuckrpg dedicated-server binary share, claimed by both
   `kube/agones/rows-tenants/chuckrpg-*` fleets, so its cut-over rolls them.
4. **The dangling `purge-base` pattern** — the runbook's purge loop leaves its
   helper snapshot as the head's parent. Add a final step that deletes the
   helper once the purge returns, and an alert for removed snapshots older
   than 7 days. Longhorn's own metrics carry neither the removed flag nor the
   age, so kube-state-metrics reads both from `snapshots.longhorn.io`.

### 4. Place volumes on purpose

- Rule: **sdb holds bulk and churn** (caches, clickhouse, valkey, game
  saves); **primary is the system disk etcd shares**, so it gets only small,
  quiet volumes. That is already the intent of `longhorn-sdb` /
  `longhorn-primary`; the gap is the default class.
- Give the default class `longhorn` a `diskSelector: ssd` through the chart,
  in `kube/storage/manifests/values.yaml`: `persistence.defaultDiskSelector`
  with `enable: true` and `selector: ssd`. The chart writes it into the
  `longhorn-storageclass` ConfigMap, from which longhorn-manager recreates the
  class, so nothing is deleted by hand; existing PVs keep their placement. New volumes that do not choose then land on sdb and
  count against phase 2's budget, so a large request fails loudly at create
  time rather than landing on the etcd disk.
- Every new PVC above 20G names its class and states its size reason in the
  manifest comment.

### 5. Later

- A backup target (S3, like CNPG's barman) for the volumes that matter:
  rareicon-world, forgejo, clickhouse, valkey. Snapshots do not survive a
  lost disk. Out of scope here, but it is the real fix for "sdb fails".
- A second data disk if phase 1 shows real growth (clickhouse) outrunning
  what phase 3 frees.

## Checks after each phase

```sh
kubectl -n longhorn-system get nodes.longhorn.io talos-4bn-whr -o json |
  jq '.status.diskStatus | map_values({max: (.storageMaximum/1073741824|floor),
      avail: (.storageAvailable/1073741824|floor), sched: (.storageScheduled/1073741824|floor)})'
kubectl -n longhorn-system get volumes.longhorn.io -o json |
  jq -r '.items[] | select(.status.robustness != "healthy" and .status.state == "attached") | .metadata.name'
```

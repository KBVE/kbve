---
audited: 2026-11-26
status: partial
issues: [120]
---

# durability-and-walls — 2026-11-18

Tracked in [#120](https://gitlab.com/kbve/workspace/-/work_items/120).

Build plan for items 3 and 5 of [platform-audit](../platform-audit/README.md):
off-node backups for Longhorn, prune/delete guards on everything stateful Argo
owns, and network walls (Talos host firewall, namespace default-deny, a policy
on the database). Everything here was read live (read-only) on
`talos-4bn-whr` / Talos v1.14.5 / Longhorn v1.12.1 / Cilium 1.20.4 on the date
above. Nothing in this plan has been applied.

Three facts drive the order of work:

1. **Nothing in Longhorn has ever left the node.** `BackupTarget/default` has
   `backupTargetURL: ""` (status: `backup target URL is empty`) since
   2025-07-31. Only Postgres is off-node (barman → S3).
2. **The gateway is not on the node IP.** Every public service rides a Cilium
   LB-IPAM VIP, `142.132.206.71`, answered by L2 announcement. Talos's
   firewall only matches packets whose destination is a node address
   (`142.132.206.74`, `10.10.0.1` — see the live `prerouting` chain), so
   default-blocking the node cannot break the gateway, mail, game UDP or BBS.
3. **The operator reaches the node over its public IP today**, not wg0:
   `kubectl` and `talosctl` both point at `142.132.206.74`, and the Mac had no
   `10.10.0.x` address at audit time. The firewall's first stage is moving the
   operator onto wg0, not writing rules.

---

## A. Off-node backups

> **Decision, 2026-11-19 (owner): S3 holds barman's Postgres backups and
> nothing else.** Its pricing rules it out for volume backups. The off-node
> target for Longhorn will be an in-house backup host reached over WireGuard
> (wg0, 10.10.0.0/16), set up later. A1-A4 below stay as the inventory and
> the Longhorn mechanics (BackupTarget, RecurringJob groups, labels, restore
> drill), but the S3 bucket, Crossplane objects and S3 credential parts are
> **not to be built**. When the home host exists, point `defaultBackupStore`
> at it: Longhorn takes `nfs://<host>:/<export>` or an S3-compatible endpoint
> (e.g. MinIO/Garage at home) via `AWS_ENDPOINTS`, and the egress to it goes
> over wg0, so the walls in part C must allow that path. Until then the
> durability layer is local: Prune=false (d23bef8a5), the Kyverno delete
> guards (e9660f4d9), Retain on the 15 durable PVs (patched live), and
> Longhorn snapshots on the node.

### A1. What CNPG already uses (the store to reuse)

| | |
| --- | --- |
| Store | AWS S3, bucket `kilobase`, region `us-east-1` (no `endpointURL`, so AWS) |
| CNPG wiring | `barmancloud.cnpg.io/v1 ObjectStore kilobase-backup-store` — `kube/kilobase/manifests/object-store.yaml:11` `destinationPath: s3://kilobase/barman/backup`, serverName `kilobase-postgres-backup` (`postgres-cluster.yaml:244`) |
| Schedule | `ScheduledBackup` daily 02:00 UTC, `prefer-standby` (`scheduled-backup.yaml:10`); retention 7d (`object-store.yaml:7`) |
| Creds | SealedSecret `kilobase-s3-secret` (keys `keyId`, `accessKey`) — `kube/kilobase/manifests/sealed-aws-s3-bucket.yaml:6` |
| Fan-out | ESO `kubernetes` provider SecretStores read it cross-namespace, gated by a per-consumer Role with `resourceNames: [kilobase-s3-secret]`: crossplane (`kube/crossplane/providers/aws-externalsecret.yaml:10-65`, RBAC `providers/rbac.yaml:13`), kbve (`kube/kbve/manifests/kilobase-s3-externalsecret.yaml`, RBAC `kube/kilobase/manifests/kbve-s3-eso-rbac.yaml`) |
| Bucket guards | Crossplane `BucketLifecycleConfiguration` (`kube/crossplane/providers/s3-backup-lifecycle.yaml`: WAL 14d, base 30d, multipart 3d, all under `barman/`); `BucketVersioning` is Observe-only and live status is **`Disabled`** |
| Live health | last base backup `2026-11-18T02:00:16Z`, first recoverability point `2026-11-10T02:00:16Z` |

Risk carried forward: the same IAM key is in kbve (axum-kbve's backup viewer)
and crossplane, and versioning is off, so any holder can delete every backup.
The Longhorn bucket below gets versioning and an orphaning delete policy; the
`kilobase` bucket should graduate `s3-bucket-versioning.yaml` from Observe to
`status: Enabled` with a noncurrent-version expiry in the same change.

### A2. Every PVC

`used` is Longhorn `actualSize` (includes snapshot chain, so an upper bound on
a full backup). No volume has ever been backed up (`status.lastBackup` empty on
all 35). Snapshots exist on 5 volumes only. All 35 volumes carry
`recurring-job-group.longhorn.io/default` (so only the weekly trim reaches
them). `allow-recurring-job-while-volume-detached=false`, so detached volumes
are skipped by recurring jobs.

| ns / PVC | req | used | Argo app | Longhorn vol | SC | reclaim | last snapshot | class |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| forgejo / gitea-shared-storage | 50Gi | 10.5G | forgejo (helm) | pvc-0d5edbf3 | longhorn | Delete | 2026-11-14 (weekly, retain 2) | **irreplaceable** — git repos + LFS |
| kilobase / storage-api-data | 20Gi | 0.47G | storage-api | pvc-31a54aaf | longhorn-primary | Delete | none | **irreplaceable** — Supabase Storage object bytes (rows in PG point at them) |
| rareicon / rareicon-world | 5Gi | 0.46G | agones-rareicon | pvc-0df78b61 | longhorn-sdb-retain | Retain | 2026-11-18 05:00 (daily, retain 7) | **irreplaceable** — world save |
| arc-runners / mc-world-data | 10Gi | 1.88G | agones-mc | pvc-c9141bf8 | longhorn | Delete | none | **irreplaceable** — Minecraft world |
| arc-runners / mc-lobby-world | 2Gi | 0.59G | agones-mc | pvc-ec47d562 | longhorn | Delete | none | **irreplaceable** — lobby world |
| headscale / data-headscale-0 | 1Gi | 0.05G | headscale (operator STS) | pvc-d8df3613 | longhorn | Delete | none | **irreplaceable** — tailnet DB, node keys |
| irc / ergo-data-pvc | 1Gi | 0.05G | irc | pvc-30b1b762 | longhorn | Delete | none | **irreplaceable** — `ircd.db`: accounts, nick/channel registrations. History is **not** here: in-memory only, MySQL off (`kube/irc/manifests/ergo-configmap.yaml:45,142`) |
| stalwart / stalwart-data | 2Gi | 0.10G | stalwart | pvc-ff439156 | longhorn | Delete | none | irreplaceable-small. **Mailboxes are in Postgres** `stalwart_v1` (`kube/stalwart/manifests/configmap.yaml:14`), so barman already covers mail |
| palworld / palworld-saves | 20Gi | 0.96G | agones-palworld | pvc-80af9e0e | longhorn | Delete | none | **irreplaceable** (parked, detached → one-off backup) |
| palworld / palworld-backups | 5Gi | 0.91G | agones-palworld | pvc-bbb969fc | longhorn | Delete | none | **irreplaceable** (parked, detached → one-off) |
| factorio / factorio-saves | 10Gi | 0.26G | agones-factorio | pvc-54d7022b | longhorn | Delete | none | **irreplaceable** (parked, detached → one-off) |
| clickhouse / data-storage-chi-…-0-0-0 | 50Gi | 39.5G | clickhouse (CHI) | pvc-9bebb6a1 | longhorn-sdb | Delete | none | **costly** — logs/metrics/telemetry history |
| clickhouse / keeper-storage-chk-…-0-0-0 | 5Gi | 0.30G | clickhouse (CHK) | pvc-86b18967 | longhorn | Delete | none | **costly** — must restore with the data volume |
| kbve / kbve-cdn-bundles (RWX) | 10Gi | 0.30G | kbve | pvc-999a8bd6 | longhorn | Delete | none | **costly** — append-only bundle store; old bundles pinned by forum/profile are not rebuilt |
| kasm / kasm-discord-profile | 5Gi | 4.95G | kasm | pvc-d4afde04 | longhorn | Delete | none | costly — browser profile/logins (detached → one-off) |
| rabbitmq-system / persistence-rabbitmq-server-0 | 10Gi | 0.24G | rabbitmq (CR) | pvc-ac339572 | longhorn | Delete | 2026-11-18 07:56 | costly-low — definitions + in-flight rows queues |
| discordsh / data-discordsh-bot-0 | 1Gi | 0.05G | discordsh (STS) | pvc-8dcdb089 | longhorn | Delete | none | costly-low |
| monitoring / storage-monitoring-grafana-0 | 2Gi | 0.30G | monitoring (STS) | pvc-e27ebcc5 | longhorn-primary | Delete | none | costly-low — UI-made dashboards, users |
| monitoring / prometheus-…-0 | 20Gi | 16.9G | monitoring (STS) | pvc-c21019be | longhorn-primary | Delete | none | costly-optional — metric history; not backed up in phase 1 |
| angelscript / windows-builder-rootdisk | 300Gi | 90.5G | angelscript | pvc-e5feb76f | longhorn | Delete | 2026-06-07 | costly — Windows VM disk; eval licence ends 2026-12-03, rebuild planned → no recurring backup |
| kilobase / supabase-cluster-{2,8,10} | 40Gi ×3 | ~2.2G each | kilobase (CNPG) | pvc-e3ef2986, pvc-632d72d7, pvc-15f90296 | longhorn | Delete | none | **covered by barman** — never Longhorn-backup a live PG volume |
| clickhouse / log-storage-chi-…-0-0-0 | 10Gi | 4.2G | clickhouse | pvc-4a0b32a0 | longhorn-sdb | Delete | none | cache — server logs |
| monitoring / alertmanager-…-0 | 1Gi | 0.05G | monitoring | pvc-6e3b80a0 | longhorn-primary | Delete | none | cache |
| valkey / valkey | 32Gi | 32.7G | valkey | pvc-eaaf27c6 | longhorn-sdb | Delete | none | cache — sccache |
| buildkit / buildkitd-cache-local | 100Gi | 104G | buildkit | pvc-7014e68e | longhorn-sdb-local | Retain | none | cache |
| gitlab-ci / gitlab-rust-cache | 60Gi | 36.0G | gitlab-runner | pvc-1a22003a | longhorn-sdb | Delete | none | cache |
| arc-runners / ows-server-build | 50Gi | 4.17G | arc-runners | pvc-d9edad7b | longhorn-sdb | Delete | none | cache — build output |
| cube / cubestore-remote-storage | 10Gi | 0.49G | cube | pvc-d4a3687c | longhorn-sdb | Delete | 2026-11-03 | cache — pre-aggregations |
| firecracker / firecracker-rootfs | 2Gi | 2.4G | firecracker-ctl | pvc-37639f20 | longhorn | Delete | none | cache — rebuilt by init Job |
| kbve / graph-data | 1Gi | 0.10G | graph | pvc-923532cd | longhorn | Delete | none | cache — CronJob rebuilds |
| reel / reel-data | 50Gi | 1.12G | reel | pvc-5964b08e | longhorn | Delete | none | cache — re-downloadable library |
| angelscript / builder-shared-storage | 50Gi | 1.57G | angelscript | pvc-5f24e1d4 | longhorn | Delete | none | cache |
| angelscript / windows-server-builder-iso | 8.5Gi | 8.36G | (CDI DataVolume) | pvc-f7315163 | longhorn | Delete | none | cache — ISO |

Also outside Longhorn and with no off-node copy — **owner action, not a
manifest**:

- **sealed-secrets keys** (`kube-system`, label
  `sealedsecrets.bitnami.com/sealed-secrets-key`, 16 keys, newest
  2026-10-23). Without them none of the 79 SealedSecrets in git decrypt — on a
  rebuilt node that includes `kilobase-s3-secret`, i.e. the key to every
  backup in this plan. Export once a month (each 30-day rotation adds one),
  `age`-encrypt, keep in the password manager and one place that is not AWS.
- **Talos secrets bundle / talosconfig** — same treatment.

### A3. Longhorn v1.12.1 — the exact objects

Live CRD shapes (`kubectl explain`, `longhorn.io/v1beta2`):

- `BackupTarget.spec`: `backupTargetURL`, `credentialSecret`, `pollInterval`,
  `syncRequestedAt`. The `backup-target*` Settings were removed in 1.8; the
  chart writes the `default` BackupTarget from `defaultBackupStore` into the
  `longhorn-default-resource` ConfigMap (present, currently empty).
- `RecurringJob.spec`: `name`, `task`, `cron`, `retain`, `concurrency`,
  `groups`, `labels`, `parameters`. `task` enum: `snapshot`,
  `snapshot-force-create`, `snapshot-cleanup`, `snapshot-delete`, `backup`,
  `backup-force-create`, `filesystem-trim`, `system-backup`. `parameters`:
  `full-backup-interval`, `volume-backup-policy`.
- `Volume.spec.backupTargetName` (defaults to `default`).
- Relevant live settings: `backup-compression-method=lz4`,
  `backup-concurrent-limit=2`, `default-backup-block-size=2` (MiB),
  `auto-cleanup-recurring-job-backup-snapshot=true`,
  `restore-volume-recurring-jobs=false`, `deleting-confirmation-flag=false`
  (chart uninstall is refused — keep it that way).
- `kube/storage/manifests/values.yaml:22` `defaultSettings.backupstorePollInterval`
  is a dead key since 1.8; move it to `defaultBackupStore.pollInterval`.
- `kube/storage/manifests/longhorn-network-policy.yaml` is ingress-only, so
  longhorn-manager/instance-manager egress to S3 is open.

**Bucket: a new one, not a `kilobase` prefix.** A separate bucket gets its
own versioning and lifecycle without touching barman's, and survives a
`kilobase` bucket mistake. Crossplane already holds a key that creates
buckets (`s3-healthcheck-cronjob.yaml:146-167`). Phase 2 swaps the shared key
for a bucket-scoped IAM user (created in the AWS console; no IAM provider
installed) delivered as a SealedSecret, the `sealed-aws-s3-bucket.yaml`
pattern.

`kube/crossplane/providers/longhorn-backup-bucket.yaml` (new; `<bucket>` must
be globally unique, e.g. `kbve-longhorn-backup`):

```yaml
# Longhorn's off-node copy. Orphaned on CR delete: losing this object must
# never take the bucket with it.
apiVersion: s3.aws.m.upbound.io/v1beta1
kind: Bucket
metadata:
    name: <bucket>
    annotations:
        argocd.argoproj.io/sync-wave: '10'
        argocd.argoproj.io/sync-options: SkipDryRunOnMissingResource=true,Prune=false,Delete=false
spec:
    managementPolicies: [Observe, Create, Update, LateInitialize]
    forProvider:
        region: us-east-1
        tags:
            ManagedBy: crossplane
            Purpose: longhorn-backup
    providerConfigRef:
        name: default
        kind: ClusterProviderConfig
---
apiVersion: s3.aws.m.upbound.io/v1beta1
kind: BucketVersioning
metadata:
    name: longhorn-backup-versioning
    annotations:
        argocd.argoproj.io/sync-wave: '11'
        argocd.argoproj.io/sync-options: SkipDryRunOnMissingResource=true
spec:
    forProvider:
        bucket: <bucket>
        region: us-east-1
        versioningConfiguration:
            status: Enabled
---
apiVersion: s3.aws.m.upbound.io/v1beta1
kind: BucketPublicAccessBlock
metadata:
    name: longhorn-backup-public-access-block
    annotations:
        argocd.argoproj.io/sync-wave: '11'
        argocd.argoproj.io/sync-options: SkipDryRunOnMissingResource=true
spec:
    forProvider:
        bucket: <bucket>
        region: us-east-1
        blockPublicAcls: true
        blockPublicPolicy: true
        ignorePublicAcls: true
        restrictPublicBuckets: true
---
# Longhorn's retain deletes blocks; versioning keeps them 30 days so a
# stolen key cannot erase history in one call.
apiVersion: s3.aws.m.upbound.io/v1beta1
kind: BucketLifecycleConfiguration
metadata:
    name: longhorn-backup-lifecycle
    annotations:
        argocd.argoproj.io/sync-wave: '12'
        argocd.argoproj.io/sync-options: SkipDryRunOnMissingResource=true
spec:
    forProvider:
        bucket: <bucket>
        region: us-east-1
        rule:
            - id: expire-noncurrent
              filter:
                  - prefix: ''
              status: Enabled
              noncurrentVersionExpiration:
                  - noncurrentDays: 30
            - id: cleanup-incomplete-uploads
              filter:
                  - prefix: ''
              status: Enabled
              abortIncompleteMultipartUpload:
                  - daysAfterInitiation: 3
```

Credential secret, ESO, matching the crossplane/kbve pattern.
`kube/kilobase/manifests/longhorn-s3-eso-rbac.yaml` (new; kilobase has no
kustomization, the file is picked up as is):

```yaml
apiVersion: rbac.authorization.k8s.io/v1
kind: Role
metadata:
    name: longhorn-kilobase-s3-access
    namespace: kilobase
rules:
    - apiGroups: ['']
      resources: ['secrets']
      resourceNames: ['kilobase-s3-secret']
      verbs: ['get', 'list', 'watch']
---
apiVersion: rbac.authorization.k8s.io/v1
kind: RoleBinding
metadata:
    name: longhorn-kilobase-s3-access
    namespace: kilobase
roleRef:
    apiGroup: rbac.authorization.k8s.io
    kind: Role
    name: longhorn-kilobase-s3-access
subjects:
    - kind: ServiceAccount
      name: longhorn-external-secrets
      namespace: longhorn-system
```

`kube/storage/manifests/longhorn-backup-externalsecret.yaml` (new; add to
`kube/storage/manifests/kustomization.yaml:4` resources):

```yaml
apiVersion: v1
kind: ServiceAccount
metadata:
    name: longhorn-external-secrets
    namespace: longhorn-system
---
apiVersion: external-secrets.io/v1
kind: SecretStore
metadata:
    name: longhorn-kilobase-s3-store
    namespace: longhorn-system
spec:
    provider:
        kubernetes:
            remoteNamespace: kilobase
            auth:
                serviceAccount:
                    name: longhorn-external-secrets
                    namespace: longhorn-system
            server:
                url: https://kubernetes.default.svc
                caProvider:
                    type: ConfigMap
                    name: kube-root-ca.crt
                    key: ca.crt
---
# Longhorn's S3 client reads AWS_* keys; no AWS_ENDPOINTS for real AWS.
apiVersion: external-secrets.io/v1
kind: ExternalSecret
metadata:
    name: longhorn-backup-s3
    namespace: longhorn-system
spec:
    refreshInterval: 1h
    secretStoreRef:
        name: longhorn-kilobase-s3-store
        kind: SecretStore
    target:
        name: longhorn-backup-s3
        creationPolicy: Owner
        template:
            engineVersion: v2
            data:
                AWS_ACCESS_KEY_ID: '{{ .keyId }}'
                AWS_SECRET_ACCESS_KEY: '{{ .accessKey }}'
    data:
        - secretKey: keyId
          remoteRef:
              key: kilobase-s3-secret
              property: keyId
        - secretKey: accessKey
          remoteRef:
              key: kilobase-s3-secret
              property: accessKey
```

`kube/storage/manifests/values.yaml` — replace line 22 and add:

```yaml
defaultBackupStore:
    backupTarget: s3://<bucket>@us-east-1/
    backupTargetCredentialSecret: longhorn-backup-s3
    pollInterval: 300
```

Recurring jobs — append to `kube/storage/manifests/recurring-jobs.yaml`. Groups
are **new names, never `default`**: the file's own header (`:9-14`) explains
`default` is on every volume, and a default-group backup would upload 250G of
caches.

```yaml
---
# 01:30: clear of the 02:00 barman base backup and the 05:00 rareicon snapshot.
apiVersion: longhorn.io/v1beta2
kind: RecurringJob
metadata:
    name: backup-irreplaceable-daily
    namespace: longhorn-system
spec:
    task: backup
    cron: '30 1 * * *'
    groups:
        - backup-irreplaceable
    retain: 14
    concurrency: 2
    parameters:
        full-backup-interval: '7'
    labels:
        kbve.com/managed-by: argocd
---
# Saturday 03:00: after the Saturday 02:00 forgejo snapshot, before Sunday's trims.
apiVersion: longhorn.io/v1beta2
kind: RecurringJob
metadata:
    name: backup-costly-weekly
    namespace: longhorn-system
spec:
    task: backup
    cron: '0 3 * * 6'
    groups:
        - backup-costly
    retain: 4
    concurrency: 1
    parameters:
        full-backup-interval: '4'
    labels:
        kbve.com/managed-by: argocd
---
# Longhorn's own objects (volumes, recurring jobs, settings) so a rebuilt node
# gets its group labels back; volume data is the jobs above.
apiVersion: longhorn.io/v1beta2
kind: RecurringJob
metadata:
    name: system-backup-weekly
    namespace: longhorn-system
spec:
    task: system-backup
    cron: '30 5 * * 6'
    groups: []
    retain: 4
    concurrency: 1
    parameters:
        volume-backup-policy: disabled
    labels:
        kbve.com/managed-by: argocd
```

Group membership. Longhorn 1.12 copies recurring-job labels from the PVC to
its Volume when the PVC carries `recurring-job.longhorn.io/source: enabled`;
the copy **replaces** the Volume's set, so the PVC must also list `default`
(weekly trim) and any group bound by hand today (forgejo-reclaim). The game
worlds leave `default` out: the trim marks their snapshots removed (#679).
For PVCs the repo writes, add to `metadata.labels`:

```yaml
recurring-job.longhorn.io/source: enabled
recurring-job-group.longhorn.io/default: enabled
recurring-job-group.longhorn.io/backup-irreplaceable: enabled   # or backup-costly
kbve.com/durability: irreplaceable                              # or costly; read by the B3 guard
```

| group | PVC (where the label goes) |
| --- | --- |
| backup-irreplaceable | `kube/storage-api/manifests/storage-api-pvc.yaml:6`, `kube/agones/rareicon/manifests/world-save.yaml:19` (+ `rareicon-world`), `kube/agones/mc/manifests/pvc.yaml:2`, `kube/agones/mc/manifests/lobby-pvc.yaml:2`, `kube/irc/manifests/ergo-pvc.yaml:2`, `kube/stalwart/manifests/pvc.yaml:2`, forgejo via `persistence.labels` at `kube/forgejo/application.yaml:40` (+ `forgejo-reclaim`) |
| backup-costly | `kube/kbve/manifests/kbve-cdn-deployment.yaml:4`, CHI/CHK via `volumeClaimTemplates[].metadata.labels` (`kube/clickhouse/manifests/clickhouse-installation.yaml:88,96`, `clickhouse-keeper.yaml:26`) |
| by hand on the Volume CR (operator/STS PVCs; same as forgejo-reclaim today) | headscale `pvc-d8df3613` → irreplaceable; rabbitmq `pvc-ac339572`, discordsh `pvc-8dcdb089`, grafana `pvc-e27ebcc5` → costly. `kubectl -n longhorn-system label volume <pv> recurring-job-group.longhorn.io/backup-<group>=enabled` |
| one-off backup now (detached) | palworld ×2, factorio, kasm: Longhorn UI → Volume → Create Backup (attaches in maintenance mode) |

### A4. Storage estimate

| group | full (lz4 on mostly pre-compressed data ≈ 1:1) | retained | schedule |
| --- | --- | --- | --- |
| irreplaceable, attached (forgejo 10.5, mc 2.5, storage-api 0.5, rareicon 0.5, small 0.2) | ~14 GB | ~20 GB (14 dailies, ~1–2%/day change, a full every 7th) | daily |
| irreplaceable, parked one-offs | ~2 GB | 2 GB | once |
| costly (ClickHouse 39.8 incl. keeper, cdn 0.3, rabbit/discordsh/grafana 0.6) | ~41 GB | ~100–110 GB (ClickHouse merges rewrite parts, so weekly deltas run 30–50%) | weekly |
| system-backup | <10 MB | — | weekly |
| **total** | | **~130 GB** | |

S3 Standard us-east-1 ≈ $0.023/GB-month → **~$3/month**, ~$5 with 30 days of
noncurrent versions. PUTs at 2 MiB blocks ≈ 25k per full ClickHouse pass
(~$0.13). Upload is free on the AWS side; a restore egresses at ~$0.09/GB.
First full pass ~60 GB. Prometheus would add ~17 GB/week of churn if wanted
later; ClickHouse's own `BACKUP … TO S3` is the better follow-up for it
(consistent, part-aware) and would let ClickHouse drop to the cache group.

### A5. Rollout

1. Crossplane bucket file → wait `kubectl get bucket.s3.aws.m.upbound.io -n crossplane-system <bucket>` SYNCED/READY.
2. RBAC + ExternalSecret → `kubectl -n longhorn-system get externalsecret longhorn-backup-s3` `SecretSynced`.
3. values.yaml `defaultBackupStore` → `kubectl -n longhorn-system get backuptarget default -o jsonpath='{.status.available}'` = `true`.
4. Manual backup of `rareicon-world` (smallest irreplaceable) from the UI; confirm `backups.longhorn.io` `state: Completed`, then run A6 against it.
5. RecurringJobs + labels; next morning check every irreplaceable Volume has `status.lastBackup`, and the second run's `Backup.status.size` is a delta, not a second full.
6. Alert: a PrometheusRule (`release: monitoring` label, or it never loads) on `longhorn_backup_state` / time since last completed backup per volume > 30h for the irreplaceable group, same shape as `kube/kilobase/manifests/backup-watchdog.yaml`.

### A6. Restore drill (monthly, and before trusting it)

Proves the bytes come back from S3 on this node, without touching the live
volume. `<url>` is the newest `Backup.status.url` of the volume under test.

```sh
VOL=pvc-0d5edbf3-53e5-4b1f-8cf2-b28359844f73   # forgejo
kubectl -n longhorn-system get backups.longhorn.io --sort-by=.status.backupCreatedAt \
  -o custom-columns=VOL:.status.volumeName,AT:.status.backupCreatedAt,STATE:.status.state,URL:.status.url \
  | awk -v v=$VOL '$1==v'
```

```yaml
apiVersion: longhorn.io/v1beta2
kind: Volume
metadata:
    name: drill-forgejo
    namespace: longhorn-system
spec:
    fromBackup: '<url>'
    size: '53687091200'
    numberOfReplicas: 1
    frontend: blockdev
    dataEngine: v1
    accessMode: rwo
---
apiVersion: v1
kind: PersistentVolume
metadata:
    name: drill-forgejo
spec:
    capacity:
        storage: 50Gi
    accessModes: [ReadWriteOnce]
    persistentVolumeReclaimPolicy: Delete
    storageClassName: longhorn-static
    csi:
        driver: driver.longhorn.io
        fsType: ext4
        volumeHandle: drill-forgejo
---
apiVersion: v1
kind: PersistentVolumeClaim
metadata:
    name: drill-forgejo
    namespace: longhorn-system
spec:
    accessModes: [ReadWriteOnce]
    storageClassName: longhorn-static
    volumeName: drill-forgejo
    resources:
        requests:
            storage: 50Gi
---
apiVersion: v1
kind: Pod
metadata:
    name: drill-forgejo
    namespace: longhorn-system
spec:
    restartPolicy: Never
    containers:
        - name: check
          image: alpine/git:2.47.2
          command:
              - sh
              - -c
              - |
                  set -e
                  n=0; bad=0
                  for r in $(find /data/git/gitea-repositories -maxdepth 2 -name '*.git' -type d); do
                    n=$((n+1)); git -C "$r" fsck --no-dangling --no-progress >/dev/null 2>&1 || { echo "FSCK FAIL $r"; bad=$((bad+1)); }
                  done
                  echo "repos=$n bad=$bad"; du -sh /data; test "$bad" -eq 0
          volumeMounts:
              - name: d
                mountPath: /data
                readOnly: true
    volumes:
        - name: d
          persistentVolumeClaim:
              claimName: drill-forgejo
              readOnly: true
```

Pass: Volume reaches `restoreRequired: false`; pod exits 0 with `repos=` equal
to `find … | wc -l` on the live pod; record wall time from Volume create to
pod exit (that is the RTO). For rareicon/mc the check is file count + size
against the live volume and the server loading the save in a scratch
GameServer. Clean up: delete Pod, PVC, PV (Delete reclaim removes the Longhorn
volume). Once it passes by hand, turn it into a CronJob beside
`kube/kilobase/manifests/backup-restore-test.yaml` (same apiserver-only CNP
pattern, `cronjob-networkpolicy.yaml`).

Whole-node DR order, for the runbook: Talos → Cilium → sealed-secrets with the
**offline key** → Longhorn → BackupTarget (needs `kilobase-s3-secret`) →
restore each Volume from backup under its old PVC name (Longhorn UI "Create
PV/PVC") → CNPG recovery (already in `postgres-cluster.yaml:245`) → let Argo
sync the apps.

---

## B. Prune and delete guards

### B1. How teardown works here (verified live)

- `kube-root` live: `automated.prune: false`, no finalizer — the memory note
  holds. Source of truth `kube/kube-root/application.yaml:30`.
  **`kube/root.yaml:42` still says `prune: true`** (the bootstrap copy): a
  fresh-cluster bootstrap from it would make removing a line from
  `kube/kustomization.yaml` delete that Application. Set it to `false` with
  the same comment.
- 82 of 92 Applications auto-prune. Inside them, a removed or renamed
  manifest is deleted. `Prune=false` stops that; `Delete=false` also keeps the
  object when its Application is deleted with the resources finalizer.
- Finalizer `resources-finalizer.argocd.argoproj.io` is on 28 apps (incl.
  storage-api, reel, windmill, discordsh, headscale, angelscript, graph,
  longhorn). Deleting one of those Applications cascades into its objects.
- Operator-made PVCs are not Argo-tracked (CNPG, RabbitMQ ownerRef'd;
  CHI/CHK carry the CHI's tracking-id, which doesn't match a PVC, so Argo
  ignores them; STS templates are not tracked). Their risk is the parent CR
  being pruned or deleted:
  - CNPG and RabbitmqCluster PVCs have ownerReferences → GC'd with the CR.
  - CHI/CHK PVCs are labelled `clickhouse.altinity.com/reclaimPolicy: Delete`
    → the operator deletes them with the CHI.
  - Every STS with templates already has `persistentVolumeClaimRetentionPolicy:
    {whenDeleted: Retain, whenScaled: Retain}` (clickhouse ×2, discordsh,
    headscale, monitoring ×3, rabbitmq).
- **A Namespace object in an auto-pruning app is the biggest lever**: pruning
  it deletes every PVC inside, whatever the PVC's own annotation says. 30
  Namespace manifests exist; none has `Prune=false`.
- Existing guards: CNPG Cluster `Prune=false,Delete=false`
  (`kube/kilobase/manifests/postgres-cluster.yaml:22`) + Kyverno
  `ValidatingPolicy kilobase-cnpg-cluster-delete-guard`
  (`kube/kilobase/manifests/cnpg-cluster-delete-guard-kyverno-policy.yaml:15`,
  DELETE denied even for cluster-admin); `storage-api-data` and
  `rareicon-world` PVCs annotated; `rareicon-world` on a `Retain` class;
  Longhorn `deleting-confirmation-flag=false`.

### B2. Every stateful object Argo manages

Add to `metadata.annotations` unless the row says otherwise:
`argocd.argoproj.io/sync-options: Prune=false,Delete=false`. (Where an
annotation already exists with other options, comma-join them.)

| app | file:line | object | guard today | add |
| --- | --- | --- | --- | --- |
| kilobase | `kube/kilobase/manifests/postgres-cluster.yaml:17` | CNPG Cluster supabase-cluster | Prune/Delete=false + Kyverno | — |
| kilobase | `kube/kilobase/manifests/namespace.yaml:2` | Namespace kilobase | none | **annotation** |
| kilobase | `kube/kilobase/manifests/object-store.yaml:2` | ObjectStore | none | annotation (WAL archiving stops if pruned) |
| kilobase | `kube/kilobase/manifests/scheduled-backup.yaml:2` | ScheduledBackup | none | `Prune=false` |
| kilobase | `kube/kilobase/manifests/sealed-aws-s3-bucket.yaml:2` | SealedSecret kilobase-s3-secret | none | annotation (barman + Longhorn creds) |
| storage-api | `kube/storage-api/manifests/storage-api-pvc.yaml:6` | PVC storage-api-data | Prune/Delete=false | — (labels from A3) |
| agones-rareicon | `kube/agones/rareicon/manifests/world-save.yaml:19` | PVC rareicon-world | Prune/Delete=false, Retain SC | — |
| rareicon | `kube/rareicon/manifests/namespace.yaml:2` | Namespace rareicon | none | **annotation** |
| forgejo | `kube/forgejo/application.yaml:40` (helm `persistence`) | PVC gitea-shared-storage | none | `persistence.annotations: {argocd.argoproj.io/sync-options: 'Prune=false,Delete=false'}` |
| stalwart | `kube/stalwart/manifests/pvc.yaml:2` | PVC stalwart-data | none | annotation |
| irc | `kube/irc/manifests/ergo-pvc.yaml:2` | PVC ergo-data-pvc | none | annotation |
| kbve | `kube/kbve/manifests/kbve-cdn-deployment.yaml:4` | PVC kbve-cdn-bundles | none | annotation |
| agones-mc | `kube/agones/mc/manifests/pvc.yaml:2`, `lobby-pvc.yaml:2` | PVCs mc-world-data, mc-lobby-world | none | annotation |
| arc-runners | `kube/github/runners/manifests/namespace.yaml:4` | Namespace arc-runners (holds the mc worlds) | none | **annotation** |
| agones-palworld | `kube/agones/palworld/manifests/saves-pvc.yaml:2`, `backups-pvc.yaml:2`, `namespace.yaml:2` | PVCs + Namespace | none | annotation ×3 |
| agones-factorio | `kube/agones/factorio/manifests/saves-pvc.yaml:2`, `namespace.yaml:2` | PVC + Namespace | none | annotation ×2 |
| headscale | `kube/headscale/manifests/headscale.yaml:10` | Headscale CR (owns the STS/PVC, `:17`) | none; STS Retain | annotation |
| clickhouse | `kube/clickhouse/manifests/clickhouse-installation.yaml:2` | ClickHouseInstallation | none | annotation **and** `reclaimPolicy: Retain` on both templates (`:88`, `:96`) |
| clickhouse | `kube/clickhouse/manifests/clickhouse-keeper.yaml:2` | ClickHouseKeeperInstallation | none | annotation + `reclaimPolicy: Retain` (`:26`) |
| clickhouse-crds | `kube/clickhouse-crds/manifests/namespace.yaml:2` | Namespace clickhouse | none | **annotation** |
| rabbitmq | `kube/rabbitmq/manifests/rabbitmq-cluster.yaml:2` | RabbitmqCluster (PVC ownerRef'd) | none | annotation |
| rabbitmq | `kube/rabbitmq/manifests/cluster-operator.yaml:2` | Namespace rabbitmq-system | none | annotation |
| discordsh | `kube/discordsh/manifests/discordsh-bot-deployment.yaml:21` | STS (VCT, whenDeleted Retain) | STS retention | — |
| discordsh | `kube/discordsh/manifests/namespace.yaml:2` | Namespace (app has resources finalizer) | none | annotation |
| monitoring | `kube/namespace/manifests/monitoring-namespace.yaml:2` | Namespace monitoring (STS PVCs Retain) | none | annotation |
| kasm | `kube/kasm/manifests/pvc.yaml:2` | PVC kasm-discord-profile | none | annotation |
| angelscript | `kube/angelscript/manifests/vm-windows-builder.yaml:2` | PVC windows-builder-rootdisk (app has finalizer → deleted with the app) | none | optional, until the rebuild |
| longhorn | `kube/storage/application.yaml:7` | the Longhorn app (finalizer + pre-delete hooks) | `deleting-confirmation-flag=false` | — keep the flag false |
| (bootstrap) | `kube/root.yaml:42` | kube-root bootstrap copy | — | `prune: false` |

Caches (valkey, buildkit, gitlab-rust-cache, ows-server-build, cubestore,
firecracker-rootfs, graph-data, reel) stay prunable on purpose.

### B3. Admission wall (Kyverno), beside the CNPG one

`Prune=false` only binds Argo. A `kubectl delete`, a namespace cascade or an
app deletion still goes through admission, and Kyverno denying it leaves a
namespace stuck `Terminating` rather than empty — that is the wanted failure.
`kube/kyverno/policies/durability-delete-guard.yaml` (new):

```yaml
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRole
metadata:
    name: kyverno:durability-guard-read
    labels:
        rbac.kyverno.io/aggregate-to-admission-controller: 'true'
        rbac.kyverno.io/aggregate-to-background-controller: 'true'
        rbac.kyverno.io/aggregate-to-reports-controller: 'true'
rules:
    - apiGroups: ['']
      resources: ['persistentvolumeclaims', 'secrets']
      verbs: ['get', 'list', 'watch']
    - apiGroups: ['clickhouse.altinity.com', 'clickhouse-keeper.altinity.com', 'rabbitmq.com']
      resources: ['clickhouseinstallations', 'clickhousekeeperinstallations', 'rabbitmqclusters']
      verbs: ['get', 'list', 'watch']
---
# To delete one on purpose: change its kbve.com/durability label first (an
# UPDATE, which this does not match), then delete.
apiVersion: policies.kyverno.io/v1
kind: ValidatingPolicy
metadata:
    name: durable-pvc-delete-guard
spec:
    validationActions: [Deny]
    failurePolicy: Fail
    evaluation:
        background:
            enabled: false
    matchConstraints:
        resourceRules:
            - apiGroups: ['']
              apiVersions: ['v1']
              operations: ['DELETE']
              resources: ['persistentvolumeclaims']
        objectSelector:
            matchExpressions:
                - key: kbve.com/durability
                  operator: In
                  values: ['irreplaceable', 'costly']
    validations:
        - expression: 'false'
          message: >-
              This PVC is labelled kbve.com/durability and holds data with no
              cheap rebuild. Relabel it first if the delete is intended.
---
apiVersion: policies.kyverno.io/v1
kind: ValidatingPolicy
metadata:
    name: stateful-cr-delete-guard
spec:
    validationActions: [Deny]
    failurePolicy: Fail
    evaluation:
        background:
            enabled: false
    matchConstraints:
        resourceRules:
            - apiGroups: ['clickhouse.altinity.com']
              apiVersions: ['v1']
              operations: ['DELETE']
              resources: ['clickhouseinstallations']
              resourceNames: ['clickhouse-cluster']
            - apiGroups: ['clickhouse-keeper.altinity.com']
              apiVersions: ['v1']
              operations: ['DELETE']
              resources: ['clickhousekeeperinstallations']
              resourceNames: ['clickhouse-keeper']
            - apiGroups: ['rabbitmq.com']
              apiVersions: ['v1beta1']
              operations: ['DELETE']
              resources: ['rabbitmqclusters']
              resourceNames: ['rabbitmq']
    validations:
        - expression: 'false'
          message: >-
              Deleting this cluster CR deletes its volumes. Remove the
              stateful-cr-delete-guard ValidatingPolicy first if intended.
---
# The only copy of the key every SealedSecret in git decrypts with.
apiVersion: policies.kyverno.io/v1
kind: ValidatingPolicy
metadata:
    name: sealed-secrets-key-delete-guard
spec:
    validationActions: [Deny]
    failurePolicy: Fail
    evaluation:
        background:
            enabled: false
    matchConstraints:
        resourceRules:
            - apiGroups: ['']
              apiVersions: ['v1']
              operations: ['DELETE']
              resources: ['secrets']
        namespaceSelector:
            matchLabels:
                kubernetes.io/metadata.name: kube-system
        objectSelector:
            matchExpressions:
                - key: sealedsecrets.bitnami.com/sealed-secrets-key
                  operator: Exists
    validations:
        - expression: 'false'
          message: >-
              sealed-secrets keys are never deleted; every SealedSecret
              sealed to this key would become unreadable.
```

Test after sync: `kubectl delete pvc -n irc ergo-data-pvc --dry-run=server`
must be refused (server-side dry-run goes through admission and deletes
nothing).

### B4. PVs to `Retain`

Dynamically provisioned PVs are not in git, so this is a one-time patch, kept
in this table. Retain means a deleted PVC leaves the PV `Released` and the
Longhorn volume intact.

```sh
for pv in pvc-0d5edbf3-53e5-4b1f-8cf2-b28359844f73 pvc-31a54aaf-69b3-490b-8bb3-2520af7756f0 \
          pvc-c9141bf8-d351-4c1f-b5ec-407054273a49 pvc-ec47d562-d7ef-4780-9b48-4516c579ff0f \
          pvc-d8df3613-af84-4143-9441-6bd4ad1f3f5e pvc-30b1b762-6c38-4cc3-8973-e689826325b2 \
          pvc-ff439156-ccac-40da-bab2-5593030f47ce pvc-80af9e0e-bf9a-4a39-99b5-f6d58b3dd423 \
          pvc-bbb969fc-d63a-46bf-825b-af970c06311d pvc-54d7022b-11a3-47b8-b5ab-44f67e4805ab \
          pvc-9bebb6a1-38f1-44bb-8cd5-1714611ec494 pvc-86b18967-ae89-46f7-8054-b5aa30b61354 \
          pvc-999a8bd6-e011-4d3c-958d-462ac59fe839 pvc-ac339572-8f4c-40d5-9aee-c2aa50b454aa \
          pvc-d4afde04-2ff1-41f9-a064-01fd3fc1dfe7; do
  kubectl patch pv $pv -p '{"spec":{"persistentVolumeReclaimPolicy":"Retain"}}'
done
```

That is forgejo, storage-api, mc ×2, headscale, ergo, stalwart, palworld ×2,
factorio, ClickHouse data + keeper, kbve-cdn, rabbitmq, kasm. Already Retain:
rareicon-world, buildkitd-cache. **Not** the CNPG PVs: CNPG deletes a
replica's PVC when it re-clones it (instances are already at 2/8/10), and
Retain would leave a 40Gi orphan each time; barman is their copy. Future
irreplaceable PVCs go on a Retain class (`longhorn-sdb-retain` exists; add a
`longhorn-retain` twin on the default disk).

---

## C. Network walls

### C1. Talos host firewall

**Live state.** `kube/talos/patches/kubelet-firewall.yaml` is the only rule:
default action accept, tcp/10250 dropped unless from 127/8,
169.254.116.108, 142.132.206.74, 10.244.0.0/16, 10.10.0.0/16. Live chains
(`talosctl get nftableschains`): `ingress` (hook input, prio -140, **policy
accept**) and `prerouting` (prio -110, policy accept), the latter accepting
anything whose destination is not `10.10.0.1`/`142.132.206.74`. The
`NetworkRuleConfig`/`NetworkDefaultActionConfig` documents are config
documents, not readable resources — the chains are their rendered form.

**What listens on the node** (`talosctl netstat -l`):

| port | proto | what | from |
| --- | --- | --- | --- |
| 6443 | tcp | kube-apiserver | operator, pods (KPR rewrites 10.96.0.1:443 → node:6443) |
| 50000 / 50001 | tcp | apid / trustd | operator; trustd only for joining nodes |
| 2379 / 2380 / 2383 | tcp | etcd / metrics | node itself (arrives on lo) |
| 10250 | tcp | kubelet | pods, node |
| 51820 | udp | wg0 (operator tunnel) | **anywhere** — peers roam |
| 51871 / 8472 | udp | cilium_wg0 / vxlan | other nodes (none) |
| 4240, 9879, 9234, 9963, 9964 | tcp | cilium health / metrics | pods |
| 9100, 8888 | tcp | node-exporter (kube-rbac-proxy) | prometheus pod |
| 7000–7900 | tcp+udp | Agones hostPorts (`kube/agones/values.yaml:76-77`; mc 7880, rows 7087 live) | anywhere |
| 30022 | tcp | forgejo ssh NodePort (`kube/forgejo/application.yaml:35-37`) | anywhere |

**How the edge is exposed.** `kbve-gateway` (Envoy Gateway, `EnvoyProxy` in
`kube/kbve/manifests/kbve-gateway.yaml:5-22`) is `type: LoadBalancer`,
`externalTrafficPolicy: Cluster`, IP pinned by `lbipam.cilium.io/ips:
142.132.206.71` from `CiliumLoadBalancerIPPool public-ip-pool`
(`kube/cilium/manifests/lb-ipam.yaml:1-10`, a /32) and announced by
`CiliumL2AnnouncementPolicy` on `^enp.*` (`.71` is in `enp195s0`'s
142.132.206.64/26). The same VIP is shared (`sharing-key: public-71`) by
stalwart 25/465/587, headscale 8443 + 3478/udp, kbve-bbs 22/6400/6401,
mc-velocity 25565, and game UDP 7977/7981/7985. Cilium KPR does the DNAT in
tc BPF on `enp195s0` and the destination is not a node address, so none of
this touches the Talos chains. NodePorts and hostPorts on `.74` are also
translated in tc BPF before netfilter, so they are expected to bypass the
firewall too; they are allowed explicitly anyway and probed in stage 3.
(Side effect: every LB service's NodePort is reachable on `.74`; not new,
not in scope.)

**Design** — `kube/talos/patches/ingress-firewall.yaml` (new; keeps
`kubelet-ingress` as is). `OPERATOR_IP` is the break-glass address, filled
at apply time and not committed.

```yaml
## Talos machine config patch — default-block ingress to the node addresses.
## Apply only by the staged rollout in docs/plans/durability-and-walls.
## The edge VIP 142.132.206.71 is not a node address and is never matched.
apiVersion: v1alpha1
kind: NetworkDefaultActionConfig
ingress: block
---
# Pods reach the host for the apiserver (KPR), kubelet, hostDNS, metrics and
# health; wg0 peers are the operator's own machines.
apiVersion: v1alpha1
kind: NetworkRuleConfig
name: trusted-tcp
portSelector:
    ports:
        - 1-65535
    protocol: tcp
ingress:
    - subnet: 10.244.0.0/16
    - subnet: 10.10.0.0/16
---
apiVersion: v1alpha1
kind: NetworkRuleConfig
name: trusted-udp
portSelector:
    ports:
        - 1-65535
    protocol: udp
ingress:
    - subnet: 10.244.0.0/16
    - subnet: 10.10.0.0/16
---
# Break-glass if wg0 is down: apiserver and apid only, one address.
apiVersion: v1alpha1
kind: NetworkRuleConfig
name: operator-admin
portSelector:
    ports:
        - 6443
        - 50000
    protocol: tcp
ingress:
    - subnet: ${OPERATOR_IP}/32
---
# The tunnel itself. Without this nothing above is reachable.
apiVersion: v1alpha1
kind: NetworkRuleConfig
name: wireguard-wg0
portSelector:
    ports:
        - 51820
    protocol: udp
ingress:
    - subnet: 0.0.0.0/0
---
apiVersion: v1alpha1
kind: NetworkRuleConfig
name: public-tcp
portSelector:
    ports:
        - 30022
        - 7000-7900
    protocol: tcp
ingress:
    - subnet: 0.0.0.0/0
---
apiVersion: v1alpha1
kind: NetworkRuleConfig
name: public-udp
portSelector:
    ports:
        - 7000-7900
    protocol: udp
ingress:
    - subnet: 0.0.0.0/0
```

Not opened, on purpose: 50001 trustd, 2379-2380 etcd (local traffic arrives
on `lo`, always accepted), 51871/8472 (single node; add with a second node).
Talos keeps `lo`, established/related and ICMP/ICMPv6 accepted in block mode
— confirm the ICMP rules in the rendered `ingress` chain before confirming
stage 3. There is no public IPv6 (only link-local on `enp195s0`).

Rollback document (removes only the default; rules alone in accept mode only
narrow their own ports):

```yaml
apiVersion: v1alpha1
kind: NetworkDefaultActionConfig
$patch: delete
```

**Staged rollout.** Each stage uses `--mode=try`: the node applies the config
in memory and reverts by itself when the timer runs out unless a normal apply
follows — it does not need the operator to reach it to revert. Never run
`--dry-run` unfiltered (machine config diffs print keys).

| stage | change | try window | prove inside the window | then |
| --- | --- | --- | --- | --- |
| 0 | none on the node. Bring wg0 up on mbp and the Air; set `talosctl config endpoint 10.10.0.1` / `node 10.10.0.1` and a kubeconfig context with `server: https://10.10.0.1:6443` (both cert SAN lists already contain 10.10.0.1 — `talosctl get certsans`). Record `OPERATOR_IP`. Confirm Hetzner Robot login, rescue-system activation, and ask Support for a KVM/LARA booking window (Robot has no KVM tab; `kube/talos/README.md:151-155`). | — | `talosctl -e 10.10.0.1 -n 10.10.0.1 version`, `kubectl --context wg get nodes` | proceed only when both work over wg |
| 1 | `operator-admin`, `trusted-tcp` restricted to port 6443 only (accept mode, so this only narrows 6443) | 5m | kubectl over wg **and** from `OPERATOR_IP`; `kubectl -n argocd get app` (pods→apiserver); a pod `kubectl auth can-i` | re-apply with `--mode=no-reboot` |
| 2 | same for 50000 | 5m | `talosctl -n 10.10.0.1 version` over wg; from `OPERATOR_IP` | re-apply `--mode=no-reboot` |
| 3 | full file above (default block) | 10m | see checklist | re-apply `--mode=no-reboot` |

```sh
N=10.10.0.1
envsubst < kube/talos/patches/ingress-firewall.yaml > /tmp/fw.yaml
talosctl -n $N patch machineconfig --mode=try --timeout=10m --patch @/tmp/fw.yaml
# … checklist …
talosctl -n $N patch machineconfig --mode=no-reboot --patch @/tmp/fw.yaml   # confirm
rm /tmp/fw.yaml
```

Stage 3 checklist, all inside the window, from an outside host that is **not**
on wg (a phone hotspot or a CI job):

- `talosctl -n 10.10.0.1 get nftableschains ingress -o yaml` shows `policy: drop` and the ICMP accepts.
- From outside: `nc -vz 142.132.206.74 6443` and `:50000` time out; `ssh -p 30022 git@142.132.206.74` reaches forgejo; `curl -sI https://kbve.com` (via .71); `nc -vzu 142.132.206.74 51820`; a Minecraft client to the mc hostPort; a UDP game connect to `.71:7985`.
- Inside: `kubectl get --raw /readyz`; a fresh pod resolves DNS; `kubectl -n monitoring` Prometheus targets for node-exporter and cilium stay up; Longhorn volumes stay `healthy`; CNPG `kubectl cnpg status`-style check shows streaming replicas; `kubectl top node` (metrics-server → kubelet).
- If anything fails: do nothing — the window reverts it.

**If the node is unreachable after a confirmed apply** (wrong `OPERATOR_IP`
and wg down at once): the console fallback is the Hetzner rescue system —
Robot → Rescue → activate Linux, then Reset → hardware reset. In rescue,
`STATE` is `/dev/sda1`, XFS, **not encrypted** (`talosctl get volumestatus
STATE`): `mount /dev/sda1 /mnt`, delete the `NetworkDefaultActionConfig`
document from `/mnt/config.yaml`, `umount`, deactivate rescue, reset. Expect
the first-boot hang `kube/talos/README.md:145-149` describes (hardware reset
again after ~10 min). A KVM booked in stage 0 makes this a console edit.

An outer wall that cannot lock the operator out at all: the Hetzner Robot
firewall (stateless, applied at the switch, editable from the web UI) can
carry the same 6443/50000/50001/2379-2380/10250 drops as a second layer. It
is per server and covers `.71` too, so it would need the gateway/mail/game
ports opened explicitly; treat it as phase 2.

### C2. Kubernetes / Cilium policies

Conventions match the tree: k8s `NetworkPolicy` for default-deny (as
`kube/firecracker/manifests/firecracker-networkpolicy.yaml`), `CiliumNetworkPolicy`
for allows with `k8s:io.kubernetes.pod.namespace` selectors, `fromEntities:
host` for probes, `toEntities: kube-apiserver` for the apiserver (KPR rewrites
the ClusterIP before policy, `kube/kilobase/manifests/cronjob-networkpolicy.yaml:5-13`).

Two traps that apply to every egress policy here:

- **Hairpin to our own hostnames.** `*.kbve.com` resolves to `.71`; Cilium's
  socket LB turns that into the Envoy pod in `kbve` before policy, so
  `toEntities: world` never matches it. Allow the `kbve-gateway` Envoy pods
  (`gateway.envoyproxy.io/owning-gateway-name: kbve-gateway`) explicitly.
  Same for `142.132.206.74:30022` → forgejo pods.
- **Hubble is off** (`kube/cilium/values.yaml:62-69`) and agent metrics are not
  exposed, so drops are watched in the agent:
  `kubectl -n kube-system exec ds/cilium -c cilium-agent -- cilium-dbg monitor --type drop`
  and `--type policy-verdict`. Rollout trick: before applying a namespace's
  policies, put its endpoints in audit mode —
  `cilium-dbg endpoint list` → `cilium-dbg endpoint config <id> PolicyAuditMode=Enabled` —
  apply, watch `policy-verdict` lines with `action audit` for 24h, add what
  is missing, then `PolicyAuditMode=Disabled`. Audit mode is per endpoint and
  lost when a pod restarts; the global `policy-audit-mode` would also relax
  the firecracker/longhorn policies, so do not use it.

#### Database (`cnpg.io/cluster=supabase-cluster`)

Live clients (`pg_stat_activity` on primary `supabase-cluster-8`, read-only;
replicas had no client connections; poolers held no server connections at
the sample):

| client_addr | pod | user | conns |
| --- | --- | --- | --- |
| 10.244.0.196 / .185 | supabase-cluster-2 / -10 (kilobase) | streaming_replica | 1 each |
| 10.244.0.23 / .94 | postgrest ×2 (kilobase) | authenticator | 4 / 3 |
| 10.244.0.27 / .153 / .203 | realtime-prod-0/1/2 (kilobase) | supabase_admin | 5 each |
| 10.244.0.108 | storage-api (kilobase) | supabase_admin | 1 |
| 10.244.0.180 | windmill-app (windmill) | postgres | 20 |
| 10.244.0.178 / .218 / .21 / .72 | windmill-workers default ×3, native (windmill) | postgres | 3 / 3 / 3 / 9 |
| 10.244.0.151 | forgejo | forgejo | 2 |
| 10.244.0.237 | stalwart | stalwart | 2 |
| 10.244.0.83 | rows (rows-chuckrpg-beta) | ows | 5 |
| (local) | pg_cron, pg_net, pg_durable, pg_failover_slots, psql | — | — |

Configured but idle at sample (ExternalSecrets / configs naming
`kilobase-rw|ro|r`, `supabase-cluster-rw|ro|r|pooler-*`): arpg, clickhouse
(PostgreSQL engine), cryptothrone, cube, discordsh, firecracker (pooler-ro +
rw; Tier 1 #1 wants it off the superuser), herbmail, kbve (incl. rows tenant
base), mail, memes, rentearth, rows, rows tenants, kilobase's supabase-auth,
supabase-meta, supabase-studio, functions (pooler), and the CI dbmate Job
(`kube/kilobase/templates/dbmate-runner-job.yaml`, runs in kilobase as
`app.kubernetes.io/name: dbmate-runner`; the CI job itself only runs kubectl,
`schemas/sql/ci.yml:35-42`). Operator: `cnpg-system`
`app.kubernetes.io/name: cloudnative-pg` → instance manager :8000. Metrics:
prometheus → 9187 (instances), 9127 (poolers) via the four PodMonitors.

`kube/kilobase/manifests/database-networkpolicy.yaml` (new):

```yaml
# Who may open a Postgres connection. Derived from pg_stat_activity plus every
# ExternalSecret that hands out a DB URL (docs/plans/durability-and-walls). A
# namespace not listed here gets a refused connection, not a slow one.
apiVersion: cilium.io/v2
kind: CiliumNetworkPolicy
metadata:
    name: supabase-cluster-instances
    namespace: kilobase
    labels:
        kbve.com/managed-by: argocd
spec:
    endpointSelector:
        matchLabels:
            cnpg.io/cluster: supabase-cluster
            cnpg.io/podRole: instance
    ingress:
        # Replication, replica join/basebackup, poolers.
        - fromEndpoints:
              - matchLabels:
                    k8s:io.kubernetes.pod.namespace: kilobase
                    cnpg.io/cluster: supabase-cluster
          toPorts:
              - ports:
                    - port: '5432'
                      protocol: TCP
                    - port: '8000'
                      protocol: TCP
        - fromEndpoints:
              - matchLabels:
                    k8s:io.kubernetes.pod.namespace: cnpg-system
                    app.kubernetes.io/name: cloudnative-pg
          toPorts:
              - ports:
                    - port: '8000'
                      protocol: TCP
        - fromEndpoints:
              - matchExpressions:
                    - key: k8s:io.kubernetes.pod.namespace
                      operator: In
                      values: [kilobase]
                    - key: app
                      operator: In
                      values:
                          - postgrest
                          - realtime-prod
                          - storage-api
                          - supabase-auth
                          - supabase-meta
                          - supabase-studio
                          - functions
              - matchLabels:
                    k8s:io.kubernetes.pod.namespace: kilobase
                    app.kubernetes.io/name: dbmate-runner
              - matchExpressions:
                    - key: k8s:io.kubernetes.pod.namespace
                      operator: In
                      values:
                          - arpg
                          - clickhouse
                          - cryptothrone
                          - cube
                          - discordsh
                          - firecracker
                          - forgejo
                          - herbmail
                          - kbve
                          - mail
                          - memes
                          - rentearth
                          - rows
                          - rows-chuckrpg-beta
                          - rows-chuckrpg-prod
                          - rows-rentearth-release
                          - stalwart
                          - windmill
          toPorts:
              - ports:
                    - port: '5432'
                      protocol: TCP
        - fromEndpoints:
              - matchLabels:
                    k8s:io.kubernetes.pod.namespace: monitoring
                    app.kubernetes.io/name: prometheus
          toPorts:
              - ports:
                    - port: '9187'
                      protocol: TCP
        # kubelet probes hit the instance manager.
        - fromEntities:
              - host
---
apiVersion: cilium.io/v2
kind: CiliumNetworkPolicy
metadata:
    name: supabase-cluster-poolers
    namespace: kilobase
    labels:
        kbve.com/managed-by: argocd
spec:
    endpointSelector:
        matchLabels:
            cnpg.io/cluster: supabase-cluster
            cnpg.io/podRole: pooler
    ingress:
        - fromEndpoints:
              - matchExpressions:
                    - key: k8s:io.kubernetes.pod.namespace
                      operator: In
                      values: [kilobase]
                    - key: app
                      operator: In
                      values: [functions, postgrest, realtime-prod, storage-api, supabase-auth, supabase-meta, supabase-studio]
              - matchExpressions:
                    - key: k8s:io.kubernetes.pod.namespace
                      operator: In
                      values:
                          - arpg
                          - clickhouse
                          - cryptothrone
                          - cube
                          - discordsh
                          - firecracker
                          - forgejo
                          - herbmail
                          - kbve
                          - mail
                          - memes
                          - rentearth
                          - rows
                          - rows-chuckrpg-beta
                          - rows-chuckrpg-prod
                          - rows-rentearth-release
                          - stalwart
                          - windmill
          toPorts:
              - ports:
                    - port: '5432'
                      protocol: TCP
        - fromEndpoints:
              - matchLabels:
                    k8s:io.kubernetes.pod.namespace: monitoring
                    app.kubernetes.io/name: prometheus
          toPorts:
              - ports:
                    - port: '9127'
                      protocol: TCP
        - fromEntities:
              - host
```

Watch: audit-mode the 3 instance + 5 pooler endpoints first; during the 24h
look for `policy-verdict … audit` to :5432 from an identity not above
(especially CronJobs that run rarely: metrics-triage, mc-presence setup, rows
tenant init). After enforcing: `pg_stat_activity` grouped by client namespace
matches the before-sample; `streaming_replica` rows still present on the
primary; `kube/kilobase/manifests/pooler-health-alert.yaml` quiet;
`backup-watchdog` and the 02:00 ScheduledBackup complete (the barman sidecar's
egress is not affected — no egress policy here). Rollback is `kubectl -n
kilobase delete cnp supabase-cluster-instances supabase-cluster-poolers` plus
the git revert.

#### windmill

Talks to: kbve-gateway Envoy → `windmill-gate:5678` (`windmill-httproute.yaml`);
gate → `windmill-app:8000` and `kong.kilobase:8000` (supabase-gateway Envoy,
`windmill-gate-deployment.yaml:50,63`); `windmill-app:8000` ← discordsh
(`kube/discordsh/manifests/configmap.yaml:19`), kbve-workflows
(`kube/kbve/manifests/kbve-workflows-deployment.yaml:57`), the kbve gate, the
instance-config Job (`windmill-instance-config.yaml:91`), and CI
`windmill-ship` on the deploy runner (`services/windmill/ci.yml`); workers →
DB, `mail-service.mail:5600` (`services/windmill/f/mail/discord_threads.ts:7`,
already admitted by `mail-ingress-allowlist`), and the internet.

```yaml
# kube/windmill/manifests/network-policy.yaml
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
    name: default-deny-all
    namespace: windmill
spec:
    podSelector: {}
    policyTypes: [Ingress, Egress]
---
apiVersion: cilium.io/v2
kind: CiliumNetworkPolicy
metadata:
    name: windmill
    namespace: windmill
    labels:
        kbve.com/managed-by: argocd
specs:
    - endpointSelector:
          matchLabels:
              app: windmill-gate
      ingress:
          - fromEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: kbve
                      gateway.envoyproxy.io/owning-gateway-name: kbve-gateway
            toPorts:
                - ports:
                      - port: '5678'
                        protocol: TCP
          - fromEntities: [host]
      egress:
          - toEndpoints:
                - matchLabels:
                      app: windmill-app
            toPorts:
                - ports:
                      - port: '8000'
                        protocol: TCP
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: kilobase
                      gateway.envoyproxy.io/owning-gateway-name: supabase-gateway
            toPorts:
                - ports:
                      - port: '8000'
                        protocol: TCP
    - endpointSelector:
          matchLabels:
              app: windmill-app
      ingress:
          - fromEndpoints:
                - matchExpressions:
                      - key: app
                        operator: In
                        values: [windmill-gate, windmill-workers, windmill-extra, windmill-instance-config-apply]
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: discordsh
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: kbve
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: gitlab-ci
                      io.cilium.k8s.policy.serviceaccount: gitlab-ci-deploy-job
            toPorts:
                - ports:
                      - port: '8000'
                        protocol: TCP
          - fromEntities: [host]
    - endpointSelector:
          matchLabels:
              app: windmill-extra
      ingress:
          - fromEndpoints:
                - matchExpressions:
                      - key: app
                        operator: In
                        values: [windmill-app, windmill-gate]
          - fromEntities: [host]
    # Everyone in the namespace: DNS, the database, each other.
    - endpointSelector: {}
      egress:
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: kube-system
                      k8s-app: kube-dns
            toPorts:
                - ports:
                      - port: '53'
                        protocol: UDP
                      - port: '53'
                        protocol: TCP
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: kilobase
                      cnpg.io/cluster: supabase-cluster
            toPorts:
                - ports:
                      - port: '5432'
                        protocol: TCP
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: windmill
    # Workers run user scripts: internet yes, the rest of the cluster only
    # where a script is known to need it.
    - endpointSelector:
          matchLabels:
              app: windmill-workers
      egress:
          - toEntities: [world]
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: mail
                      app: mail
            toPorts:
                - ports:
                      - port: '5600'
                        protocol: TCP
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: kbve
                      gateway.envoyproxy.io/owning-gateway-name: kbve-gateway
            toPorts:
                - ports:
                      - port: '443'
                        protocol: TCP
                      - port: '80'
                        protocol: TCP
    - endpointSelector:
          matchLabels:
              app: windmill-app
      egress:
          - toEntities: [world]
```

Watch: workers are where unknown dependencies hide (scripts calling
`*.svc` names). Audit-mode the 4 worker endpoints for a full day of
schedules; `windmill-ship` CI and the instance-config Job must run once
inside the window. Windmill's own DB role (Tier 1 #2) is separate.

#### clickhouse

Clients (`system.query_log`, 7 days to 2026-12-21, read-only):

| Client | User | Evidence |
| --- | --- | --- |
| vector DaemonSet | `kbve_ingest` | user agent `Vector/0.62.0` |
| vector `alerts-poll` CronJob | `kbve_ingest` | `Python-urllib`, every 5 minutes, 93 short-lived IPs |
| kbve `metrics-deployment`, `metrics-triage`, `metrics-advisor` | `kbve_ingest` | pod IPs, and minutes :17 and 06:47 |
| kbve `dashboard-proxy` | `kbve_dashboard_reader` | pod IP |
| cube-worker | `admin` | `clickhouse-js`, pod IP |
| kilobase `supabase-advisor` CronJob | `kbve_ingest` | curl at :17 every 6h |

The short-lived `kbve_ingest` IPs are mostly `alerts-poll`; its freed IPs are
reused by gitlab-ci jobs, which are not clients. By config, unseen in the
sample: kilobase `functions`, discordsh, the palworld and factorio shippers
(scaled to 0), and the PostSync Jobs in `clickhouse` itself. The server has no
PostgreSQL-engine table and no dictionary, so it gets no egress to the
database. Nothing scrapes the operator, so Prometheus gets no allow.

Manifests, in `kube/clickhouse/manifests/`:

- `network-policy.yaml` names that traffic with `enableDefaultDeny` off, so
  it drops nothing. Cilium adds an allow-all entry below the named ones.
- `network-policy-default-deny.yaml` enforces. It stays out of
  `kustomization.yaml` until the audit is clean.

Audit, with only the first file synced:

1. `cilium-dbg endpoint list` in the agent gives the three endpoint ids.
2. `cilium-dbg bpf policy get <id>` must show the named entries beside the
   allow-all one. If it shows only allow-all, use audit mode (above) instead.
3. For 24h, `cilium-dbg monitor --type policy-verdict --related-to <id>`: a
   line with `match all` is traffic no rule names. Add it, or decide it stays
   out. Unlike audit mode this survives a pod restart.
4. List the default-deny file in `kustomization.yaml`, in its own MR. To back
   out, revert that MR: Argo prunes the policy.

Watch after enforcing: `system.query_log` grouped by address and user agent
must lose no client; vector's own error logs (`vector top`, buffer growth);
the operator reconcile status of the CHI/CHK (`kubectl get chi,chk -n
clickhouse` STATUS Completed). The `admin/networks/ip: 10.244.0.0/16` line in
`clickhouse-installation.yaml` stays: it is the user-level wall, this is the
network one.

#### rabbitmq-system

Clients, read live 2026-12-23 (read-only, no exec):

| Client | Port | Evidence |
| --- | --- | --- |
| `rows-chuckrpg-beta/rows` | 5672 | the only pod outside the namespace whose spec names the broker; 2 connections, and one consumer on each of `rows.spinup.0` and `rows.shutdown.0` |
| `rows/rows` | 5672 | same env, scaled to 0 |
| `rows-chuckrpg-prod`, `rows-rentearth-release` | 5672 | overlays in `kube/rows/tenants`, not deployed; named so a first deploy is not cut off |
| cluster operator | 15672 | its source at v2.23.3 (`internal/rabbitmqclient`): deprecated-feature check every 5 minutes, node health and version on each reconcile |
| Prometheus | 15692 | PodMonitor `rabbitmq`, every 30s; the metrics plugin was already on |
| broker nodes | 4369, 25672 | headless Service `rabbitmq-nodes`; one replica today, so no traffic between pods |
| kubelet | 5672, 15672, operator 8081 | readiness and startup probes in the live specs |
| apiserver | operator 9443 | defaulting and validating webhooks, `failurePolicy: Fail` |

Not clients: KEDA (the
`ows-rabbitmq-auth` TriggerAuthentication exists, no ScaledObject uses it; add
`keda-operator` with the first one), the arc-runners launcher (it may read the
credentials, but nothing there does), `rows-seed` (Postgres only). None of the
CronJobs, Longhorn recurring jobs or repo Windmill scripts names the broker. A
script made only in the Windmill UI would not show in the repo.

Night and weekly jobs: the broker has accepted 3 AMQP logins since it started
on 2026-12-21 23:55 UTC, all three explained by `rows`. Before that, its hourly
received packets stayed between 1497 and 1806 from 2026-12-13 to 2026-12-24,
over two Sundays, with no spike. A client sending a few packets a week could
hide in that, which is what the audit is for.

The broker needs no egress beyond its peers and DNS: the 4.4.2 peer discovery
plugin works out the seed node by name and does not call the apiserver.

Manifests, in `kube/rabbitmq/manifests/`, split as for clickhouse:
`network-policy.yaml` names the traffic and drops nothing;
`network-policy-default-deny.yaml` enforces and stays out of
`kustomization.yaml` until the audit is clean. Audit as for clickhouse, on the
broker and operator endpoints, for 7 days so a weekly job is seen, with one
Argo sync of `rabbitmq` and one restart of `rows` inside the window.

`rows` treats the broker as optional and stays Ready without it. The alert
`RabbitmqRowsConsumersLost` fires when its queues have too few consumers for 5
minutes, and `RabbitmqScrapeMissing` when Prometheus cannot read the broker;
the latter must be quiet, with the target up, before the enforcing step.
Neither sees a lost producer connection. After release 0.1.54 `rows` reopens it
and reports it as `rows_mq_producer_up`, which no ServiceMonitor reads in the
tenant namespaces yet. Compare before and after:

```bash
kubectl get --raw '/api/v1/namespaces/rabbitmq-system/services/rabbitmq:15692/proxy/metrics/detailed?family=queue_consumer_count' | grep queue_consumers
kubectl get --raw '/api/v1/namespaces/rabbitmq-system/services/rabbitmq:15692/proxy/metrics' | grep -E '^rabbitmq_(connections|auth_attempts_total)'
kubectl logs -n rows-chuckrpg-beta deploy/rows --since=1h | grep RabbitMQ
kubectl logs -n rabbitmq-system deploy/rabbitmq-cluster-operator --since=1h | grep '"level":"error"'
```

`rows.shutdown.0` keeps its one consumer (and `rows.spinup.0`, up to release 0.1.54), and `rows` logs
no `RabbitMQ unavailable` or `RabbitMQ consumer unavailable`. A `kubectl apply
--dry-run=server` of the RabbitmqCluster proves the webhook still answers.

To back out, revert the commit that lists the file: Argo prunes the policy.
Up to release 0.1.54, then restart any `rows` pod that was cut off: its producer
connects only once, at startup. Later releases reconnect by themselves.

#### gitlab-ci

Job pods (`job.runner.gitlab.com/pod` exists, SA `gitlab-ci-job`, or the
deploy runner's `gitlab-ci-deploy-job` / `gitlab-ci-dbmate` /
`gitlab-ci-vm-start` — `kube/gitlab/runners-deploy/manifests/values.yaml:37-38`)
need: DNS, the internet (gitlab.com, registries, crates), buildkitd :1234
(`kube/gitlab/runners/manifests/values.yaml:33`; buildkit's own policy already
admits exactly these pods), our hostnames via the gateway (Forgejo LFS on
git.kbve.com), forgejo ssh, and — deploy SAs only — the apiserver and
`windmill-app:8000`. `gitlab-rust-cache-holder` needs nothing. Nothing
connects in.

```yaml
# kube/gitlab/runners/manifests/network-policy.yaml (add to kustomization)
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
    name: default-deny-all
    namespace: gitlab-ci
spec:
    podSelector: {}
    policyTypes: [Ingress, Egress]
---
apiVersion: cilium.io/v2
kind: CiliumNetworkPolicy
metadata:
    name: ci-jobs
    namespace: gitlab-ci
    labels:
        kbve.com/managed-by: argocd
specs:
    - endpointSelector:
          matchExpressions:
              - key: job.runner.gitlab.com/pod
                operator: Exists
      egress:
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: kube-system
                      k8s-app: kube-dns
            toPorts:
                - ports:
                      - port: '53'
                        protocol: UDP
                      - port: '53'
                        protocol: TCP
          - toEntities: [world]
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: buildkit
                      app.kubernetes.io/name: buildkitd
            toPorts:
                - ports:
                      - port: '1234'
                        protocol: TCP
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: kbve
                      gateway.envoyproxy.io/owning-gateway-name: kbve-gateway
            toPorts:
                - ports:
                      - port: '443'
                        protocol: TCP
                      - port: '80'
                        protocol: TCP
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: forgejo
                      app.kubernetes.io/name: forgejo
            toPorts:
                - ports:
                      - port: '2222'
                        protocol: TCP
    - endpointSelector:
          matchExpressions:
              - key: io.cilium.k8s.policy.serviceaccount
                operator: In
                values: [gitlab-ci-deploy-job, gitlab-ci-dbmate, gitlab-ci-vm-start]
      egress:
          - toEntities: [kube-apiserver]
            toPorts:
                - ports:
                      - port: '443'
                        protocol: TCP
                      - port: '6443'
                        protocol: TCP
    - endpointSelector:
          matchLabels:
              io.cilium.k8s.policy.serviceaccount: gitlab-ci-deploy-job
      egress:
          - toEndpoints:
                - matchLabels:
                      k8s:io.kubernetes.pod.namespace: windmill
                      app: windmill-app
            toPorts:
                - ports:
                      - port: '8000'
                        protocol: TCP
```

Watch: job pods are short-lived, so audit mode per endpoint does not work
here. Land it on a quiet day, then run one pipeline per job shape (rust build
with buildkit, web build, `dbmate-status`, `windmill-plan`, a release that
pushes to the registry and to Forgejo LFS) and read `cilium-dbg monitor
--type drop` filtered on `gitlab-ci` identities while they run. Any job that
talks to ClickHouse/valkey/DB directly will show up here — none is expected
(`grep` of every `ci.yml` finds none). Rollback: delete the two objects.

### C3. Order

1. C1 stage 0 (operator onto wg0) — no risk, unblocks everything else.
2. B2 annotations + B3 Kyverno + B4 Retain — no traffic change.
3. A (bucket → creds → target → first manual backup → drill → jobs).
4. C2 clickhouse, rabbitmq (smallest client sets), then windmill (audit 24h),
   then gitlab-ci, then the database (audit 24h).
5. C1 stages 1–3.

The riskiest single step is C1 stage 3 (default-block on a remote single node
with no on-demand console). Its guards: stage 0 proven first, `--mode=try`
self-revert, an external probe list, and the rescue-system edit of an
unencrypted STATE partition as the last resort.

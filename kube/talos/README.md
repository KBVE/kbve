# Talos node

One node, `talos-4bn-whr` at `142.132.206.74`, control plane and workload alike.
Everything in the cluster goes down when it reboots.

## What it runs

| | |
|---|---|
| Talos | v1.14.5 |
| Kubernetes | v1.36.6 |
| etcd | 3.7.3 |
| Schematic | `613e1592b2da41ae5e265e8789429f22e121aab91cb4deb6bc3c0b6262961245` |
| Extensions | `siderolabs/iscsi-tools`, `siderolabs/util-linux-tools` |
| Kernel modules | `nbd`, `iscsi_tcp`, `configfs` |

The schematic in `../talos.yaml` also lists `wireguard-tools`; the node was
installed from one without it. WireGuard itself is in the kernel and `wg0`
comes up from `patches/wireguard-wg0.yaml`, so only the `wg` CLI is missing.
Upgrade with the ID above unless the extension is wanted.

Installer images come from the factory, never `ghcr.io/siderolabs/installer`,
which stopped being published at 1.14:

```
factory.talos.dev/installer/613e1592b2da41ae5e265e8789429f22e121aab91cb4deb6bc3c0b6262961245:<version>
```

## Why an upgrade here is not `talosctl upgrade`

Learned on v1.13.0 -> v1.13.11, which cost two outages:

- `talosctl upgrade` installs, then drains, then reboots. A drain cannot finish
  on one node. It times out after the install with the node cordoned and every
  evicted pod Pending; the new version sits staged for the next boot.
- A graceful reboot stops all pods, Longhorn's engines and share-managers
  included, then hangs unmounting the Longhorn volumes left with nothing behind
  them. It gave up after forty minutes. `reboot --mode force` is what got out.
- Every pod comes back at once. Multus was OOMKilled at 512Mi doing that
  (`kube/multus` now gives it 2Gi), and anything with `imagePullPolicy: Always`
  on an image that can no longer be pulled stays down.

So the install and the reboot are separate steps, the reboot is forced, and
the database is shut down cleanly first, because a forced reboot kills every
process before it syncs and Longhorn's engines go with them.

## Upgrade

Last done v1.14.4 -> v1.14.5 on 2026-11-03. Set `V` to the target. Client
first: move `talosctl` in `.prototools` to `$V` and `moon run version-sync:pin-global`;
`talosctl version --client` must then report `$V`. The 1.13 client has no
`--no-reboot`.

talosctl and kubectl reach the node only over wg0, at `10.10.0.1`; bring wg0
up first. With wg0 down, the way in is the Hetzner rescue system.

### Before the window

Nothing restarts.

```sh
N=10.10.0.1
talosctl -n $N health
# Every image of ours on Always is pulled again after the reboot: its pod stays
# down if gitlab.com does not answer, or if the last column, its pull secret, is empty.
kubectl get pods -A -o json | jq -r '.items[] | .metadata.namespace as $ns |
  ([.spec.imagePullSecrets[]?.name] | join(",")) as $secret |
  (.spec.containers + (.spec.initContainers // []))[] |
  select(.image | startswith("registry.gitlab.com/kbve/workspace/")) |
  select(.imagePullPolicy == "Always") | "\($ns) \(.image) \($secret)"'
# Every Longhorn disk well over 25% free. Under storage-minimal-available-percentage
# a disk is under DiskPressure, and auto-salvage will not bring a faulted replica
# back on it: on v1.14.4 sdb-longhorn sat at 18.8% and twelve volumes stayed faulted.
kubectl -n longhorn-system get nodes.longhorn.io -o json | jq -r '.items[] |
  .status.diskStatus | to_entries[] |
  "\(.key) \(.value.storageAvailable * 100 / .value.storageMaximum | floor)% free"'
# Nothing left from the last window. An undeleted set was most of that full disk.
kubectl -n longhorn-system get snapshots.longhorn.io -L kbve.com/snapshot-set |
  grep pre-talos
```

### In the window

About ten minutes down. Wait for CI to be idle first: the runners are on this
node, and a release job killed mid-push leaves a manifest half written. Keep
the window and its after-checks clear of Sunday 04:00: the weekly trim in
`kube/storage/manifests/recurring-jobs.yaml` can mark every
snapshot removed, this window's safety set too; only the game worlds are left out.

```sh
N=10.10.0.1
V=v1.14.5
IMAGE=factory.talos.dev/installer/613e1592b2da41ae5e265e8789429f22e121aab91cb4deb6bc3c0b6262961245:$V

talosctl -n $N etcd snapshot ~/talos-etcd-$(date +%F).db

# A Longhorn snapshot of every attached volume: what a volume damaged by the
# forced stop is reverted to. They stay on the node, so they are no backup
# against losing it. Before the hibernation, which detaches postgres's volumes.
# Build caches are skipped: a damaged one is deleted, not reverted.
TAG=pre-talos-$(date +%Y%m%d%H%M)
kubectl -n longhorn-system get volumes.longhorn.io -o json | jq -r '.items[] |
  select(.status.state == "attached") |
  select(.status.kubernetesStatus.pvcName // "" |
    IN("buildkitd-cache", "gitlab-rust-cache") | not) |
  .metadata.name' |
while read -r vol; do
  kubectl apply -f - <<EOF
apiVersion: longhorn.io/v1beta2
kind: Snapshot
metadata: {name: $TAG-$vol, namespace: longhorn-system, labels: {kbve.com/snapshot-set: $TAG}}
spec: {volume: $vol, createSnapshot: true}
EOF
done
kubectl -n longhorn-system get snapshots.longhorn.io -l kbve.com/snapshot-set=$TAG \
  -o jsonpath='{range .items[*]}{.status.readyToUse}{"\n"}{end}' | sort | uniq -c   # all true

# A fresh base backup to S3, then wait for it to complete.
BACKUP=supabase-cluster-pre-talos-$(echo ${V#v} | tr . -)
kubectl apply -f - <<EOF
apiVersion: postgresql.cnpg.io/v1
kind: Backup
metadata:
  name: $BACKUP
  namespace: kilobase
spec:
  cluster:
    name: supabase-cluster
  method: plugin
  pluginConfiguration:
    name: barman-cloud.cloudnative-pg.io
EOF
kubectl -n kilobase get backup $BACKUP -w

# Postgres shuts down cleanly; the volumes stay. Wait on the instances only:
# the pgbouncer poolers carry the cluster label and keep running hibernated.
kubectl -n kilobase annotate cluster supabase-cluster cnpg.io/hibernation=on --overwrite
kubectl -n kilobase get pods -l cnpg.io/cluster=supabase-cluster,cnpg.io/podRole=instance -w

talosctl -n $N upgrade --image $IMAGE --no-reboot
# Bump the tag in patches/install-image.yaml to $V and apply it: a reinstall
# from a plain installer comes back without iscsi-tools.
# Check CI again here: pushes from other sessions start pipelines mid-window.
# Test jobs alone are an acceptable kill; anything pushing an image is not.
talosctl -n $N reboot --mode force
```

### If it does not come back

The first boot of v1.14.4 hung: ping answered, every TCP port refused, apid
never started, and after 48 minutes there were no logs to read. A hardware
reset booted it clean, apid up 17 seconds after the kernel. The first
boot of v1.14.5 hung the same way; apid answered fourteen minutes after the
reboot. Treat the hang as the normal case, not a one-off.

- apid not answering ~10 minutes after the reboot: Hetzner Robot, the server's
  Reset tab, "Execute an automatic hardware reset".
- Second boot hangs too: the rescue system, or a KVM console, and pick GRUB
  slot B, the previous version. Robot has no KVM tab; a KVM/LARA console is
  requested through Support, so ask before it is needed.

### After

```sh
talosctl -n $N version                  # $V
talosctl -n $N health
talosctl -n $N netstat -lu | grep ':53 '
talosctl -n $N get extensions
kubectl -n kilobase annotate cluster supabase-cluster cnpg.io/hibernation=off --overwrite
kubectl -n kilobase get cluster supabase-cluster       # 3/3, healthy
kubectl get deploy,sts,ds -A                            # every READY full
kubectl get fleets -A
# A DaemonSet that does not tolerate every taint can come back counted while the
# node still had its boot taints: desired=0, misscheduled=1, its pod running
# but never recreated if it dies. Longhorn's two did on v1.14.2. Touching the
# DaemonSet recounts it; touching the node does not, annotations are ignored.
kubectl get ds -A -o jsonpath='{range .items[?(@.status.numberMisscheduled>0)]}{.metadata.namespace} {.metadata.name}{"\n"}{end}' |
  while read -r ns ds; do kubectl -n $ns annotate ds $ds kbve.com/resync=$(date +%s) --overwrite; done
kubectl -n longhorn-system get volumes.longhorn.io      # attached ones healthy
# Faulted: longhorn-manager can fail replicas on a stale instance-manager IP at
# boot, and auto-salvage refuses a disk under DiskPressure ("is unschedulable
# for replica"). Lowering the floor let it salvage all twelve within a minute.
kubectl -n longhorn-system get volumes.longhorn.io -o json |
  jq -r '.items[] | select(.status.robustness == "faulted") | .metadata.name'
#   kubectl -n longhorn-system patch settings.longhorn.io storage-minimal-available-percentage \
#     --type=merge -p '{"value":"15"}'
#   and back to "25" once space is freed.
kubectl delete pods -A --field-selector=status.phase=Failed
```

The next day, once the after-checks are clean, let the snapshot set go: each
one holds every block written since. The 10-05 set was never deleted and held
~300 GB of sdb by 10-17. A snapshot on a detached volume is only purged once
the volume attaches.

Deleting only marks a snapshot removed. Its blocks stay until a purge merges
it into its child, and a snapshot whose child is the volume head has nothing
to merge into, so each volume first needs a newer snapshot. The 10-17 sets
were deleted and sat on ~275 GB for two weeks; this freed them in minutes.

```sh
# $TAG from the window; -L kbve.com/snapshot-set on a get finds it again.
VOLS=$(kubectl -n longhorn-system get snapshots.longhorn.io -l kbve.com/snapshot-set=$TAG \
  -o jsonpath='{range .items[*]}{.spec.volume}{" "}{end}')
kubectl -n longhorn-system delete snapshots.longhorn.io -l kbve.com/snapshot-set=$TAG
# The manager API is not on the pod's localhost, so port-forward fails; call it
# from a pod. A purge that answers 500 is racing the snapshot: rerun it alone.
PURGE='B=http://longhorn-backend:9500/v1/volumes
for V in $VOLS; do
  curl -s -o /dev/null -X POST -H "Content-Type: application/json" \
    -d "{\"name\":\"purge-base-$BASE\"}" "$B/$V?action=snapshotCreate"
  sleep 2
  curl -s -o /dev/null -w "$V %{http_code}\n" -X POST "$B/$V?action=snapshotPurge"
done'
kubectl -n longhorn-system run lh-purge --rm -i --restart=Never --image=curlimages/curl:8.23.0 \
  --overrides="$(jq -n --arg vols "$VOLS" --arg base "$(date +%Y%m%d%H%M)" --arg sh "$PURGE" '{spec: {
    securityContext: {runAsNonRoot: true, runAsUser: 100, seccompProfile: {type: "RuntimeDefault"}},
    containers: [{name: "c", image: "curlimages/curl:8.23.0", command: ["sh", "-c", $sh],
      env: [{name: "VOLS", value: $vols}, {name: "BASE", value: $base}],
      securityContext: {allowPrivilegeEscalation: false, capabilities: {drop: ["ALL"]}}}]}}')"
kubectl -n longhorn-system get snapshots.longhorn.io -l kbve.com/snapshot-set=$TAG   # none left
```

The purge leaves its `purge-base-*` helper as the head's parent, holding every
block the filesystem has freed since. Delete it once the purge completes; it
then sits removed, and only a trim can reach through it. ext4 skips block
groups it already trimmed since mount, so a trim on a volume that has not
remounted reclaims little. On 11-12 buildkitd-cache held 115G for 48G of files
after delete and trim, and 52G after a restart of buildkitd and one more trim.

```sh
kubectl -n longhorn-system get snapshots.longhorn.io -o name | grep "purge-base-$BASE" |
  xargs kubectl -n longhorn-system delete
# Restart the volume's workload when it is idle, then trim it from a pod:
#   curl -X POST "$B/$V?action=trimFilesystem"
```

### Rollback

Talos keeps the previous version in the other boot slot:

```sh
talosctl -n $N rollback
```

## Not covered

Longhorn has no backup target, so apart from postgres (barman-cloud to S3) no
volume on this node has a copy anywhere else. The snapshots above cover a
damaged filesystem, not a lost disk.

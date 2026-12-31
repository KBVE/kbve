# Forgejo — Git LFS + Actions

Self-hosted Git forge for LFS storage (UE game assets on sdb) and CI.

## Prerequisites

### 1. Create database schema + user

Connect to the CNPG cluster and create the Forgejo schema:

```bash
kubectl port-forward -n kilobase svc/supabase-cluster-rw 54322:5432
```

```sql
CREATE SCHEMA IF NOT EXISTS forgejo;
CREATE USER forgejo WITH PASSWORD '<password>';
GRANT ALL ON SCHEMA forgejo TO forgejo;
ALTER DEFAULT PRIVILEGES IN SCHEMA forgejo GRANT ALL ON TABLES TO forgejo;
ALTER DEFAULT PRIVILEGES IN SCHEMA forgejo GRANT ALL ON SEQUENCES TO forgejo;
```

### 2. Create admin secret

```bash
kubectl create namespace forgejo
kubectl create secret generic forgejo-admin \
  --namespace forgejo \
  --from-literal=username=kbve-admin \
  --from-literal=password=<your-password> \
  --from-literal=email=admin@kbve.com
```

### 3. Create database credential secret

The database password needs to be available to Forgejo. Update the
`PASSWD` field in `application.yaml` or use an ExternalSecret.

## Post-Deploy Setup

### Add SSH keys

```bash
kubectl port-forward svc/forgejo-http -n forgejo 3000:3000
# Open http://localhost:3000 → login → Settings → SSH Keys
```

### Configure GitHub mirror

In Forgejo UI: New Migration → GitHub → paste private repo URL + deploy key.

### Configure LFS in GitHub repo

Add `.lfsconfig` to your GitHub repo:

```ini
[lfs]
    url = https://forgejo.kbve.com/<org>/<repo>.git/info/lfs
```

## Staff accounts

Nobody makes an account by hand. `forgejo-staff-sync` runs every 10 minutes and
gives everyone with a staff permission on kbve.com an account:
`<username>@herbmail.com`, signed in through KBVE, in the `Staff` team of the
`KBVE` org. Losing staff takes them out of the team, and blocks the account if
the job made it and its address is still the herbmail one. It never makes or
changes an admin.

`manifests/staff-sync/config.json` holds the rest:

- `repos`: what the team may write.
- `links`: KBVE username to an older Forgejo account to tie to it. That account
  then signs in through KBVE and no longer with its password.
- `hold`: staff the job leaves alone: no new account, no change to one they have.

A token for git and LFS, without the web page:

```bash
kubectl -n forgejo exec deploy/forgejo -c forgejo -- forgejo admin user \
  generate-access-token --username <name> --token-name <machine> \
  --scopes write:repository --raw
```

## Architecture

```
GitHub (private, source of truth)
    ↓ SSH deploy key (read-only mirror)
Forgejo (mirror + LFS on sdb via Longhorn)
    ↓ local clone
Forgejo Actions runner (builds with code + assets)
```

## Storage

- **LFS objects**: `/data/lfs` inside Forgejo PVC (50Gi on Longhorn)
- **Database**: `forgejo` schema in kilobase CNPG cluster (shared Postgres)
- **SSH**: NodePort 30022 → `forgejo.kbve.com:30022`

## Scheduled workflows are off

`[cron.start_schedule_tasks]` is disabled in `application.yaml`, so no workflow's
`on: schedule` starts here. `KBVE/kbve` still carries the GitHub crons, which ask
for `ubuntu-latest`; no runner has that label, so each run waited 24h, was
cancelled as abandoned and logged `head commit is missing in event payload`
([forgejo#14738](https://codeberg.org/forgejo/forgejo/pulls/14738)). Before
turning it back on, disable those workflows in the repo's Actions tab.

## LFS garbage collection stays off

**Never run Forgejo's LFS GC, by cron, admin API or admin page.** The commits
live on GitLab and only the blobs are pushed here, so `KBVE/workspace` on this
Forgejo is an empty repository and every LFS object looks unreferenced. A run of
`gc_lfs` deletes each one older than its `OLDER_THAN`, needed by `main` or not
(#480).

`[cron.gc_lfs]` states `ENABLED: false` in `application.yaml`, and
`tools/kube-policy/lfs_gc.py` fails CI if that changes. The chart takes one
`gitea.config` key per app.ini **section**, so it has to be the dotted key
`cron.gc_lfs:`; nested under `cron:` it is ignored.

An unneeded object has no automatic way out. When the volume fills, grow it, or
compare the store against the oids in the GitLab history first.

## Backup

`forgejo-lfs` in `tools/backup/targets.json` copies `/data/lfs` to the Air once a
day, at the first hourly run after 10:00 UTC that finds the Air awake, and on to
the owner's drive when it is plugged in there.

Each place holds every object once, under `forgejo-lfs/objects/`, and nothing
there is ever removed, whatever happens to this store. A run fetches what is
missing, checks every object against its hash, and fetches a damaged one again.
The dated folders beside it hold only each run's record and index. A run is
degraded, and the overdue alert follows, when `main` points at an object that
the copy or this store does not hold.

To restore, copy the missing objects into any clone's `.git/lfs/objects`, which
has the same layout, and `git lfs push --object-id origin <oid>...`.

`tar` runs in `backup-reader-0`, which mounts only `lfs`, read-only, and has no
secret and no network. The backup account can read that pod and exec in it, and
reaches nothing else in this namespace.
Another volume is backed up the same way: a reader in its namespace, and a row.

## Trim

ext4 deletes do not unmap blocks, so freed space stays pinned in the Longhorn
volume until a filesystem trim.

- **Trim**: Longhorn `RecurringJob forgejo-filesystem-trim-weekly` (Sun 03:00) in
  `kube/storage/manifests/recurring-jobs.yaml`, with
  `removeSnapshotsDuringFilesystemTrim: true` (values.yaml) so snapshot-chain
  space is reclaimed too. `forgejo-snapshot-weekly` runs Sat 02:00, retain 2,
  and the trim marks snapshots removed, so neither is a backup.
- **Scoping**: both jobs target the `forgejo-reclaim` group, **not** Longhorn's
  cluster-wide `default` group, so they only touch the LFS volume. Binding is via
  a label on the CSI-created Volume CR (not in git) — re-apply it if the PVC is
  ever recreated:

    ```bash
    kubectl -n longhorn-system label volume \
      $(kubectl -n forgejo get pvc gitea-shared-storage -o jsonpath='{.spec.volumeName}') \
      recurring-job-group.longhorn.io/forgejo-reclaim=enabled --overwrite
    ```

### Check the volume

```bash
kubectl exec -n forgejo deploy/forgejo -- du -sh /data/lfs

# actualSize should track the live filesystem size.
kubectl get volumes.longhorn.io -n longhorn-system \
  -o custom-columns=NAME:.metadata.name,SIZE:.spec.size,ACTUAL:.status.actualSize
```

## DNS

Add `forgejo.kbve.com` A record pointing to `142.132.206.74` in Cloudflare.
Grey-cloud if you want SSH to work directly, or proxied for HTTPS-only access.

---
audited: 2027-01-01
status: in-progress
issues: []
---

# live-move: the cluster deploys from this repository

Tracked in [#17795](https://github.com/KBVE/kbve/issues/17795), part of
[#17559](https://github.com/KBVE/kbve/issues/17559).

Argo CD has read this repository since 2027-01-01, so steps 1 to 3 are behind us
and a merge to `main` is a deploy. Step 4 has begun: `supportdate-web` and
`cityvote-web` run from ghcr.io. Every step marked **live** still waits for the
owner's go-ahead on the day.

## What still depends on GitLab

| What | Where it is set | Moves in |
| --- | --- | --- |
| Pods pull our images | `registry.gitlab.com/kbve/workspace/*` | step 4 |
| Database migrations | GitLab's `dbmate-status` and `dbmate-up` jobs | step 5 |
| Windmill scripts | GitLab's `windmill-plan` and `windmill-ship` jobs | step 5 |
| The SQL drift check clones the repository and opens issues | `kube/kilobase/manifests/sql-drift-*.yaml` | step 5 |
| The GitLab webhook and the GitLab runners | `kube/functions`, `kube/gitlab` | step 6 |

`kube/jam` also runs an image from another GitLab project,
`kbve/thatgamecompany`. It is not part of this move and keeps working.

## Two facts that set the order

- **`kube-root` manages itself.** Its own file is in the tree it syncs, with
  self-heal on. Pointing the live object here lasts only if `main` here already
  says so in that file. If it still names GitLab, Argo points itself back.
- **Since the switch, a GitLab release deploys nothing.** It would still build
  an image and still edit GitLab's manifest, but Argo no longer reads that.
  Releases are made from here.

## Steps

### 1. Get `main` ready

Done before Argo read this repository, so nothing live changed.

- [x] Merge `dev` into `main`. `kube/` differs in 22 files between them. This
      merge also publishes any image version that is not on ghcr.io yet.
- [x] Protect `main`: it requires `Release images` and a review, for everyone. A
      push to `main` is a deploy.
- [x] Compare `kube/` with GitLab's file by file. The one file missing here is
      the WireGuard peers patch, which stays out of this repository. Compared
      again after the switch: no change on GitLab was left behind.

### 2. Releases write versions here

Nothing live changes.

- [x] A bump writes the version into the app's page, `version.toml` and manifests
      in one pull request to `dev`.
- [x] `images.yml` publishes from `dev`, so images exist before a release.
- [x] `Release images` is a required check on `main`.
- [ ] Try it on one small service and check that only its version lines change.
      A first bump also moves that service's image to ghcr.io, so read the
      settings it needs before that, as in step 4.

### 3. Argo CD reads from here

- [x] **Live:** on GitLab, add `https://github.com/KBVE/kbve.git` to
      `sourceRepos` in `kube/argocd/projects/{root,platform,workloads}.yaml` and
      let it sync. Without this Argo refuses the new source. It only allows an
      address; nothing moves yet.
- [x] In the same change, add a repository entry for that address with a fetch
      depth of 1. This repository is about 2.7 GB with its history, against
      199 MB on GitLab, so a full fetch could time out. At depth 1 it is about
      130 MB. No login is needed.
- [x] Here, make the same addition, keep GitLab's address beside it, and change
      all 96 `repoURL` lines to that exact spelling. Merge to `main`.
- [ ] Freeze `kube/` and all releases on GitLab, then compare `kube/` again.
- [ ] Run `argocd app diff` on a few apps against this repository. Only the
      source may differ.
- [x] **Live:** patch the source of the `kube-root` object. Never delete and
      recreate it, because it owns every other Application.
- [x] Check that every Application is Synced and Healthy, and that no pod
      restarted. Fourteen with several sources went Unknown, because Argo asked
      GitHub for the last GitLab commit it had synced. A hard refresh of each
      fixed it.

**Going back** to GitLab's address is no longer clean: step 4 has begun, and
GitLab's files name the old images and lack what merged here since. Revert the
pull request here instead.

### 4. Images come from ghcr.io

One service per pull request. Each is **live** when it reaches `main`, and
restarts that service. To go back, revert the pull request.

On 2026-12-31, 45 of the 55 image versions the manifests name could be pulled
from `ghcr.io/kbve/kbve` without a login. The two registries hold separate builds
of each version, so read a service's required settings before moving it: some
built-in addresses were removed when the code became public.

1. Done: `supportdate-web`, then `cityvote-web`.
2. The other sites and small services.
3. The game servers, when no one is playing.
4. `edge`, `kbve-gate` and `mail`: sign-in and mail depend on them.
5. `kilobase` last and by itself, after a checked backup. It restarts the
   database.

The ten that cannot be pulled:

| Images | What to do |
| --- | --- |
| `firecracker-node-web`, `firecracker-python-net`, `firecracker-python-web` | A newer version is published. Move to it and test it. |
| `agones-factorio`, `agones-factorio-relay`, `agones-palworld`, `agones-palworld-relay`, `agones-palworld-savetool` | Only parked manifests name them. Remove the manifests, or leave them parked. |
| `kasm-void` | At zero replicas with a saved profile. Decide before anything is removed. |
| `herbmail` | The old mail image. Point the mail server's hook at `mail`, then retire it. |

### 5. The jobs that reach into the cluster

Pull request code must never reach these. Each needs a runner or an operator
inside the cluster that only ever runs reviewed code from `main`.

- [ ] Database migrations: show the status, then wait for a person to approve
      the run, as GitLab does now. `migrations-prod.yml` does this on a runner of
      its own; `kube/github/dbmate-runner/README.md` has the steps to turn it on. Until this works, keep applying them from
      GitLab, and copy each new migration there first.
- [ ] Windmill: the same way, plan first and then ship.
- [ ] The SQL drift check: clone from here, which needs no token, and open its
      issues here.

### 6. Switch GitLab off

After two weeks without needing it:

- [ ] Remove GitLab's address from the AppProjects, then its registry pull
      secrets.
- [ ] Stop its release jobs, schedules, runners and webhook.
- [ ] Make the GitLab project read-only. Do not delete it: its registry holds
      the images needed to go back.

## To decide

1. **How a new version reaches `main`.** Decided on 2026-12-31: images are built
   from `dev`, and merging `dev` into `main` is the deploy.
2. **Where step 5 runs.** Suggested: a runner inside the cluster, tied to a
   protected environment that needs a maintainer's approval.
3. **When to freeze GitLab.** Step 3 needs a quiet hour with no releases.

## Not checked

- The live cluster, beyond a read-only look on 2026-12-31 that found 90
  Applications Synced and Healthy. Compare again before step 3.
- Whether each ghcr.io image starts with the settings its manifest gives it.

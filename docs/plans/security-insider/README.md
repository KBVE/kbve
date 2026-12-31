---
audited: 2026-11-26
status: partial
issues: [135]
---

# Insider and escape items left from issue #1

Tracked in [#135](https://gitlab.com/kbve/workspace/-/work_items/135).

What is left of the Critical/High items in issue #1 that are about escaping a
container or crossing a trust boundary from inside: buildkitd, the CI runners,
firecracker-ctl and standing cluster-admin. The KEDA wildcard, Crossplane
`escalate`/`bind` and `crossplane:masters` are done (`ec87741d`; #1, #3); not
repeated here. Line numbers are at `2461f6d2`.

Short version: three of the four named items are already fixed in git. The
item that still matters is not one the issue named. rows patches whole Fleet
specs in `arc-runners`, which is a privileged-PSA namespace, so a compromised
rows pod can start a privileged pod on the node (§1.5). The other open item is
the trust boundary inside buildkitd: every branch shares one daemon and its
caches with `main`'s release builds.

## 1. Where things stand

### 1.1 buildkitd: privileged, unauthenticated, now fenced by one NetworkPolicy

- One Deployment in `arc-runners`, `privileged: true`
  (`kube/github/runners/manifests/buildkitd.yaml:103-104`). It listens on
  `tcp://0.0.0.0:1234` with no TLS (`:94-97`) and runs `moby/buildkit:v0.34.1`
  (`:91`). Its service-account token is not mounted (`:88`).
- `arc-runners` enforces `privileged` PSA
  (`kube/github/runners/manifests/namespace.yaml:9`). The namespace also holds
  the mc and rows Agones fleets (`kube/agones/mc/manifests/fleet.yaml`,
  `kube/agones/rows-tenants/*/manifests/fleet.yaml`), both GitLab runner
  managers, and their runner-token Secrets
  (`kube/gitlab/runners/manifests/gitlab-runner-externalsecret.yaml:41-61`).
- **Ingress is already fenced** (`buildkitd.yaml:198-229`, commits `50b0fd21`
  and `f376b262`). Only pods in `gitlab-ci` that carry `kbve.com/stack: gitlab-ci`
  and the executor's `job.runner.gitlab.com/pod` label reach port 1234. The CNI
  is Cilium with kube-proxy replacement (`kube/cilium/values.yaml:26`), so the
  policy is enforced.
- **There is no egress policy.** By default buildkitd runs RUN steps in the
  daemon's own network namespace, so a Dockerfile's RUN step reaches the network
  as an `arc-runners` pod (inferred: no `[worker.oci] networkMode` in
  `buildkitd.yaml:36-41`, so the default applies). Anything that admits the
  `arc-runners` namespace admits build steps too, for example
  `kube/valkey/manifests/valkey-networkpolicy.yaml:16`.
- **Gaps in the ingress fence (inferred, not verified live):**
  - With default Cilium settings the node itself (the `host` identity) can reach
    every pod, and there is one node. So the hostNetwork pods
    (`kube/monitoring/manifests/values.yaml`,
    `kube/multus/manifests/multus-daemonset.yaml`) reach `:1234` whatever the
    policy says.
  - `cni.exclusive: false` (`kube/cilium/values.yaml:6`) lets Multus attach
    secondary interfaces, and Cilium does not police those.
  - The orphan `kube-flannel`/`kube-proxy` DaemonSets may still be on the node
    (`kube/cilium/MIGRATION.md:25-29`).
- **No insecure entitlements.** The daemon args carry no
  `--allow-insecure-entitlement`, and no Dockerfile or `ci.yml` uses
  `security=insecure` or `network=host`. A build step therefore runs inside
  buildkitd's runc sandbox. Escaping that sandbox means root on the node,
  because the parent is privileged.
- **Client and daemon versions differ.** Clients run `moby/buildkit:v0.34.0`
  (`.gitlab/ci/templates.yml:29`); the daemon runs v0.34.1. The comment at
  `templates.yml:21-23` says they should be pinned together.
- **Stale comment.** `buildkitd.yaml:54-55` mentions a nightly
  `buildkitd-prune` CronJob. No such object exists in the repo
  (`git grep buildkitd-prune` matches only that comment).

### 1.2 The trust boundary inside buildkitd (the part the issue called "gate who can change Dockerfiles")

- **Every job pod can talk to buildkitd.** `BUILDKIT_HOST` is set runner-wide
  (`kube/gitlab/runners/manifests/values.yaml:32-35`). Both runners stamp the
  same pod labels (`runners/manifests/values.yaml:178-181`,
  `runners-deploy/manifests/values.yaml:80-83`), so the NetworkPolicy cannot
  tell them apart. Any job on any branch, not only image jobs, can run
  `buildctl` with any Dockerfile.
- **Cache mounts are shared across branches.** Each Dockerfile names its cache
  mounts by a fixed `id`, for example
  `services/wallet/Dockerfile:12-15` (`kbve-wallet-sccache`,
  `kbve-wallet-target`). A cache mount belongs to the daemon, not to a ref, so
  a branch build can write files into the sccache or `target/` that the next
  `main` release build compiles from. The Dockerfile is in the branch, so the
  branch author picks the `id`.
- **The registry build cache is shared too.** Every image build imports and
  exports `type=registry,ref=$IMAGE:buildcache,mode=max`
  (`templates.yml:356-357`, `services/wallet/ci.yml:81-82`) whatever the
  branch.
- **A branch can publish a release tag before `main` does.** Image jobs run as
  `when: manual` on any branch whose changes match
  (`services/wallet/ci.yml:56-62`). They push `$IMAGE:$VERSION` and `:latest`
  (`:75`), where `$VERSION` comes from the branch's own `version.toml`. When
  `main` later bumps to that version, `exit_if_already_published`
  (`templates.yml:258-281`, called at `services/wallet/ci.yml:72`) exits 0, and
  the deploy job repoints the manifests at the branch's image. 17 `ci.yml`
  files use one of the two publish guards.
- **Every job pod carries `GITLAB_PUSH_TOKEN`**, on every branch
  (`runners/manifests/values.yaml:150-176`). The file says so itself.
- The pipeline config comes from the branch, so no rule in a `ci.yml` can
  constrain a malicious branch author. The gates that can hold sit outside the
  branch: runner config (`config.toml` is in this repo but rendered by Argo
  from `main`), cluster policy, and GitLab project settings.

### 1.3 CI runner SA: pod create/exec in a privileged namespace. Fixed in git

- `90bc34d6` set `runners.jobNamespace: gitlab-ci`
  (`runners/manifests/values.yaml:18`, `runners-deploy/manifests/values.yaml:10`).
  The chart now writes each manager's Role (`pods`, `pods/exec`, `secrets` …,
  `values.yaml:211-224`) into `gitlab-ci`. That namespace enforces `baseline`
  (`kube/gitlab/runners/manifests/job-namespace.yaml:16`).
- The drain Roles from that commit have been removed
  (`git ls-files '*drain-rbac*'` is empty).
- `a5977598`: job pods run as `gitlab-ci-job`, which has no bindings, no token
  and no overwrite (`runners/manifests/values.yaml:58-60`,
  `job-serviceaccount.yaml:17`).
- **Residual: the two managers share one namespace.** Both managers hold
  `get/list secrets` and `create pods` in `gitlab-ci`. That namespace also
  holds:
  - the deploy runner's `gitlab-deploy-windmill`, sourced from
    `windmill-superadmin-token`
    (`runners-deploy/manifests/job-windmill-token-externalsecret.yaml:54-59`);
  - `gitlab-ci-dbmate`, which has `automountServiceAccountToken: true` and is
    bound in `kilobase` (`runners-deploy/manifests/job-serviceaccounts.yaml:17-31`,
    `kube/kilobase/manifests/arc-runner-dbmate-rbac.yaml`).

  So the general (branch) manager can read the protected runner's Windmill
  superadmin token, or start a pod as `gitlab-ci-dbmate`. Job pods cannot do
  this, because they have no token. The risk is a compromised general manager
  pod, and §1.5 is one way to compromise it.

### 1.4 firecracker-ctl as root: fixed in git

- `b4dbfad1`: the image runs as `10001` (`services/firecracker/Dockerfile:135`).
  Privilege is held only as file capabilities: the jailer gets
  MKNOD/SYS_ADMIN/SYS_CHROOT, and firecracker-ctl gets NET_ADMIN as permitted
  only. setuid bits are stripped (`:119-127`).
- All three Deployments drop ALL and add back only that set. They use the
  Localhost seccomp profile `operator/firecracker-jailer.json` and a read-only
  root filesystem (`kube/firecracker/manifests/firecracker-deployment.yaml:88-109`,
  `firecracker-net-deployment.yaml:167-189`,
  `firecracker-direct-deployment.yaml:108-128`).
- **Residual, low:**
  - The namespace stays `privileged`
    (`firecracker-namespace.yaml:7`), because SYS_ADMIN/MKNOD are outside
    baseline.
  - The `gluetun` sidecar runs as root with NET_ADMIN
    (`firecracker-net-deployment.yaml:74-79`); the issue lists that under Low.
  - The `monitoring` ingress rule admits any pod in that namespace to all of
    `:9001` (`firecracker-networkpolicy.yaml:37-43`), not only the Prometheus
    pods or only `/metrics`.

### 1.5 New: rows can rewrite Fleet pod templates in the privileged namespace

- Role `agones-allocator-for-ows` grants `get/patch/update` on `fleets` and
  `patch` on `gameservers` in `arc-runners`
  (`kube/rows/manifests/launcher-agones-rbac.yaml:12-23`).
- The following accounts are bound to it:
  - `rows:ows-instancelauncher` (`:35-37`);
  - every tenant's `rows-instancelauncher`, through a Kyverno GeneratingPolicy
    (`kube/rows/manifests/rows-tenant-allocator-kyverno.yaml:92-118`).
- The rows pods run as those accounts
  (`kube/rows/tenants/base/deployment.yaml:30`,
  `kube/rows/manifests/rows-deployment.yaml:30`), and rows serves the public
  `api-beta.chuckrpg.com`.
- rows scales a fleet with a JSON merge patch on the Fleet object itself, not
  through `/scale` (`services/rows/src/agones/client.rs:180-197`). So the grant
  covers the whole spec, `spec.template` included, and the Agones controller
  turns that template into pods in a namespace that admits `privileged: true`,
  `hostPath`, or any ServiceAccount in `arc-runners`.
- A remote-code bug in rows therefore reaches root on the node and the runner
  tokens next to it. This is the same class as the issue's "CI runner SA can
  create pods in a privileged-PSA namespace". It was not listed because it goes
  through a CRD.
- rows' GameServer patches touch only `metadata.labels`
  (`services/rows/src/agones/sdk.rs:51-58,87-95,127-133`).
- `arc-runners` cannot simply drop to `baseline`. Agones `portPolicy: Dynamic`
  (`kube/agones/mc/manifests/fleet.yaml:33`) and velocity's `hostPort: 25565`
  (`kube/agones/mc/manifests/velocity-deployment.yaml:58`) both use hostPorts,
  which baseline forbids.

### 1.6 Standing cluster-admin SAs: nothing to do in git

- `rg "name: cluster-admin" kube` finds nothing: no binding to `cluster-admin`
  is defined in the repo.
- `cdi/cdi-bootstrap` exists only on the cluster.
  `longhorn-system/longhorn-support-bundle` is rendered by the upstream chart.
  Both were split out as issues (#17, #18, #20), now closed; cdi-bootstrap
  is gone per the #1 close-out.

## 2. Options

### 2.1 rows → Fleet template (§1.5)

| Option | Cost | Breaks |
| --- | --- | --- |
| **A. ValidatingAdmissionPolicy:** when the requester is a rows launcher SA, a Fleet UPDATE must leave `spec.template` unchanged and a GameServer UPDATE must leave `spec` unchanged | S, one manifest in the `kube/meta/manifests/meta-exposure-guard.yaml` style | Nothing rows does today |
| B. Switch rows to the `fleets/scale` subresource and drop `patch` on `fleets` | M: code plus RBAC, and the comment at `client.rs:180-181` says `/scale` was flaky | Fleet restarts, if `/scale` is still flaky |
| C. Move the fleets out of `arc-runners` into a namespace with a hostPort-tolerant policy | L: every fleet, the allocator RBAC, `ROWS_AGONES_NAMESPACE`, the Agones `gameservers.namespaces` list | Allocation during the move |

**Recommend A.** It is enforced in-process by the API server, with no
dependency on Kyverno, and closes the path whichever way rows is compromised.
B is the cleaner end state; do it later if `/scale` proves reliable.

### 2.2 buildkitd network: NetworkPolicy and mTLS

**NetworkPolicy (have ingress; add egress).** Add `Egress` to
`buildkitd-ingress`, or as a sibling `buildkitd-egress`, allowing:

- DNS to `kube-system` on 53/UDP and 53/TCP;
- `0.0.0.0/0` except `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`,
  `169.254.0.0/16` and `100.64.0.0/10`, the same shape as
  `firecracker-ctl-direct-policy` (`kube/firecracker/manifests/firecracker-networkpolicy.yaml:187-208`).

Pod CIDR `10.244.0.0/16` and service CIDR `10.96.0.0/12`
(`kube/cilium/MIGRATION.md:200`) both fall inside the exceptions. No Dockerfile,
`ci.yml` or template references `cluster.local` or a `10.x` address, so no
build is known to need an in-cluster endpoint. Inferred and not verified:
Cilium does not let CIDR rules select the node itself, so the node's public IP
(kubelet `:10250`, apiserver `:6443`) stays blocked too. Cost S. Breaks any
build that pulls from an in-cluster mirror; none was found.

Ingress tightening that is worth having alongside:

- a distinct pod label per runner (for example `kbve.com/runner: general` /
  `deploy`) set in each `config.toml`, so later policy can tell the runners
  apart;
- confirm Cilium `allow-localhost` and remove the orphan flannel/kube-proxy
  DaemonSets (`MIGRATION.md:25-29`). Those are live checks, not repo changes.

**mTLS.** buildkitd takes `--tlscacert/--tlscert/--tlskey`. With a CA set it
requires client certificates. buildctl takes
`--tlscacert/--tlscert/--tlskey` or `--tlsdir`. I have not checked in v0.34.1
whether buildctl reads these from the environment; if it does not, all 17
`buildctl build` call sites need the flags. The certificates could come from
cert-manager (`kube/cert-manager`): a CA Issuer, a server certificate for
`buildkitd.arc-runners.svc.cluster.local`, and a client certificate delivered
into `gitlab-ci` and mounted by a `pod_spec` patch.

What mTLS buys **today is small**. `config.toml` is runner-wide (see the
comment at `values.yaml:150-157`), so every job pod would carry the client
certificate, and the insider is a job pod. It closes only the paths that go
around the NetworkPolicy (host identity, Multus, a future policy mistake).
Costs:

- `cache-watchdog` dials `tcp://127.0.0.1:1234` (`buildkitd.yaml:146`). It needs
  the client certificate, or a shared `emptyDir` on `/run/buildkit` so it can
  use the unix socket. The probes already use the in-container socket.
- Certificate rotation restarts buildkitd (reloader is on, `:66`). The
  `Recreate` strategy (`:77-78`) means a rotation fails builds that are in
  flight.

mTLS is worth its cost only together with §2.3, where a release-only daemon
gets a client certificate that only the protected runner holds. **Recommend:
egress policy now; mTLS only as part of §2.3.**

### 2.3 The branch/release trust boundary in buildkitd (§1.2)

| Option | Cost | Closes | Breaks |
| --- | --- | --- | --- |
| A. Per-branch cache ids / branch-scoped tags in `ci.yml` | M | nothing against an insider: the branch edits its own `ci.yml` and Dockerfile | — |
| **B. Second buildkitd for releases.** `buildkitd-release` with its own PVC; ingress only from deploy-runner job pods (via the new label); the protected runner sets `BUILDKIT_HOST` to it; `main` image jobs move to tag `kbve-k8s-deploy` | L: second 150Gi PVC, a cold cache on first release, `.buildkit` template and `resource_group` per daemon | Cache-mount poisoning and `buildcache` poisoning of releases (once release builds also stop importing the branch-writable registry cache) | Release builds slow until the cache warms. The deploy runner is sized small (`runners-deploy/manifests/values.yaml:41-46`) and its `concurrent: 2` must cover image jobs |
| C. GitLab protected container tags (or deploy-token-only push) for `v*`/semver and `latest`, and `exit_if_already_published` on `main` refusing a tag whose provenance is not a `main` pipeline | S in repo, plus a project setting (**human**) | Branch pre-publishing a release tag | Manual branch image runs can no longer push release tags; they would push `$IMAGE:branch-<slug>` instead |

**Recommend C first, then B.** C is cheap and closes the pre-publish path,
which needs no exploit at all. B is the real boundary but has a real
throughput cost, and the owner should choose it.

### 2.4 buildkitd without `privileged`

- **Rootless** (`moby/buildkit:v0.34.1-rootless`). Needs seccomp and AppArmor
  `Unconfined`. Baseline forbids both, so the namespace still needs `privileged`
  PSA, but the container is no longer privileged. It needs user namespaces on
  the Talos kernel; if they are off, `--oci-worker-no-process-sandbox` weakens
  step-to-daemon isolation. The cache PVC changes owner, so the cache starts
  cold.
- **`hostUsers: false`** (pod user namespaces, Kubernetes 1.33). Cannot be
  combined with `privileged: true`. Only useful with rootless.

Neither has been tried here. The overlayfs-on-ext4 note at `buildkitd.yaml:38-41`
shows that snapshotter behaviour on this kernel has surprised before. **Defer**
until B in §2.3 lands; then try it on the branch daemon first, where a failure
costs only branch builds.

### 2.5 Manager co-tenancy in `gitlab-ci` (§1.3 residual)

Move the deploy runner's jobs to their own namespace, `gitlab-ci-deploy`
(baseline). That means:

- `runners.jobNamespace` in `runners-deploy/manifests/values.yaml:10`;
- the two SAs from `job-serviceaccounts.yaml`;
- the Windmill ExternalSecret, its SecretStore and SA;
- a `gitlab-registry` ExternalSecret;
- the subjects in `kube/kilobase/manifests/arc-runner-dbmate-rbac.yaml:60-63`
  and `kube/windmill/manifests/deploy-runner-windmill-token-rbac.yaml:23-26`.

Cost M. Breaks deploy jobs for one sync if the namespace or SA ordering is
wrong (sync waves `-2`/`-1`, as in `job-namespace.yaml:20`). Do this after
§2.1 A, which removes the easiest way to reach the general manager.

## 3. Work list

Ordered by risk removed per unit of effort. One MR each.

1. **Fleet/GameServer template guard (S).**
   - Add `kube/rows/manifests/agones-template-guard.yaml`. The directory has no
     kustomization; `kube/rows/application.yaml:22` applies it as plain YAML,
     so a new file there is enough.
   - Write two `ValidatingAdmissionPolicy` + `Binding` pairs in the
     `meta-exposure-guard.yaml` style. Both use `failurePolicy: Fail`, a
     `matchConstraints.namespaceSelector` of
     `kubernetes.io/metadata.name: arc-runners`, and a `matchCondition`:

     ```
     request.userInfo.username == 'system:serviceaccount:rows:ows-instancelauncher' ||
     (request.userInfo.username.startsWith('system:serviceaccount:rows-') &&
      request.userInfo.username.endsWith(':rows-instancelauncher'))
     ```

   - Fleets: `agones.dev` `fleets`, `UPDATE`, validation
     `object.spec.template == oldObject.spec.template`.
   - GameServers: `agones.dev` `gameservers`, `UPDATE`, validation
     `object.spec == oldObject.spec`.
   - Check:

     ```bash
     kubectl apply --dry-run=server -f kube/rows/manifests/agones-template-guard.yaml
     kubectl -n arc-runners patch fleet mc-fabric --type merge --dry-run=server \
       -p '{"spec":{"template":{"metadata":{"labels":{"x":"y"}}}}}' \
       --as=system:serviceaccount:rows-chuckrpg-beta:rows-instancelauncher      # denied
     kubectl -n arc-runners patch fleet <rows fleet> --type merge --dry-run=server \
       -p '{"spec":{"replicas":1}}' \
       --as=system:serviceaccount:rows-chuckrpg-beta:rows-instancelauncher      # allowed
     ```

     After that, the rows `/fleet-restart/trigger` path must still scale
     (watch `kubectl get fleets -n arc-runners`).

2. **buildkitd egress policy (S).**
   - In `kube/github/runners/manifests/buildkitd.yaml`, add `Egress` with DNS
     plus public `0.0.0.0/0` minus the private, link-local and CGNAT ranges
     (§2.2).
   - Fix the stale `buildkitd-prune` comment (`:54-55`).
   - Bump the client to `moby/buildkit:v0.34.1` in `.gitlab/ci/templates.yml:29`.
   - Check:
     - `kubectl kustomize kube/github/runners/manifests`;
     - after sync, run one `.image-build` job (for example `kbve-wallet`
       manual) and one pnpm-heavy build (`apps/kbve/web`). Both must pass;
     - from a throwaway Dockerfile `RUN nc -zw3 valkey.<ns>.svc 6379` must fail;
     - from the same Dockerfile `RUN wget -q -O- https://registry.gitlab.com`
       must succeed.

3. **Release tags cannot be pre-published from a branch (S + human).**
   - **Human:** enable GitLab container tag protection for semver and `latest`
     on `registry.gitlab.com/kbve/workspace/*`, or confirm it is not available
     on this tier.
   - In repo: in `.gitlab/ci/templates.yml`, the publish guards refuse on a
     non-default branch to push anything but `$IMAGE:branch-$CI_COMMIT_REF_SLUG`.
     On the default branch, `exit_if_already_published` must not treat a tag as
     released unless a `main` pipeline pushed it. One way: the release push
     also writes an OCI annotation or label with `CI_COMMIT_REF_NAME`, and the
     guard reads it.
   - The 17 `ci.yml` call sites change only if they spell the script out (as
     `services/wallet/ci.yml` does) instead of extending `.image-build`.
   - Check: a manual image job on a branch pushes only the branch tag (registry
     UI or `crane ls`); a `main` bump of a version that a branch had pushed
     still builds.

4. **Deploy runner jobs in their own namespace (M).** As §2.5.
   - Check:
     - `helm template gitlab-runner-deploy gitlab/gitlab-runner --version 0.94.2 -f kube/gitlab/runners-deploy/manifests/values.yaml`
       shows the Role in `gitlab-ci-deploy`;
     - `kubectl auth can-i get secrets/gitlab-deploy-windmill -n gitlab-ci-deploy --as=system:serviceaccount:arc-runners:gitlab-runner`
       returns `no`;
     - `kubectl auth can-i create pods -n gitlab-ci-deploy --as=system:serviceaccount:arc-runners:gitlab-runner`
       returns `no`;
     - `schemas/sql/ci.yml`'s dbmate job and `windmill-ship` still pass on
       `main`.

5. **Per-runner pod label (S).**
   - Add `"kbve.com/runner" = "general"` / `"deploy"` to the two `pod_labels`
     blocks.
   - Require `general` in the buildkitd ingress rule (`buildkitd.yaml:221-226`).
   - This is a prerequisite for 6.
   - Check: `kubectl kustomize kube/github/runners/manifests`; a branch image
     job still builds.

6. **Release buildkitd (L, human decision).** §2.3 B.
   - Add `buildkitd-release` (Deployment, PVC, Service, ConfigMap reuse) in a
     new namespace `buildkit` rather than `arc-runners`, so that neither daemon
     shares a namespace with the game servers. Move the branch daemon there in
     the same MR.
   - Ingress: only `kbve.com/runner: deploy` pods to the release daemon, and
     only `general` to the branch one.
   - Release jobs: `tags: [kbve-k8s-deploy]` and `BUILDKIT_HOST` from the
     deploy runner's `environment`. Drop `--import-cache` from the
     branch-writable `buildcache` ref, or use a `buildcache-release` ref that
     only the protected runner writes.
   - Optional: mTLS on the release daemon only (§2.2), with the client
     certificate delivered into the deploy namespace.
   - Check: `kubectl kustomize` for the new tree; a release on `main` builds
     and deploys; a branch job cannot connect to `buildkitd-release`
     (`buildctl --addr tcp://buildkitd-release.buildkit.svc:1234 debug workers`
     times out).

7. **Rootless buildkitd trial on the branch daemon (L, after 6).** §2.4.
   - Check: one Rust and one pnpm image build pass on the branch daemon, and
     `kubectl get pod -n buildkit -o yaml` shows no `privileged`.

8. **firecracker monitoring ingress (S).**
   - In `firecracker-networkpolicy.yaml:37-43,130-136,180-186`, add a
     `podSelector` for the Prometheus pods (`app.kubernetes.io/name: prometheus`;
     confirm the label in `kube/monitoring`).
   - Check: `kubectl kustomize kube/firecracker/manifests`; the
     `firecracker-ctl` ServiceMonitor targets stay up.

Not on this list, because they are live operations covered elsewhere: deleting
`cdi-bootstrap`'s binding, the longhorn support-bundle check, and the orphan
flannel/kube-proxy DaemonSets (`kube/cilium/MIGRATION.md:25-29`).

## 4. Open questions

1. Who holds Developer (push to any branch) on `kbve/workspace`? That sets how real the §1.2 insider is.
2. Is the `kbve-k8s` runner limited to protected branches, or does it take every branch and MR pipeline? The manual image rules imply every branch.
3. What can `GITLAB_PUSH_TOKEN` do: push to `main` directly, or only open branches/MRs? Every branch job holds it.
4. Is GitLab container tag protection available on this project's tier?
5. Is the throughput cost of a second buildkitd (§2.3 B) acceptable, given that release builds already serialise on `resource_group: buildkitd`?
6. Does Cilium run with `allow-localhost` at its default, so the node can reach buildkitd? (`cilium config view | grep allow-localhost`)
7. Are the orphan `kube-flannel`/`kube-proxy` DaemonSets still on the node?
8. Are unprivileged user namespaces enabled on this Talos build (`sysctl user.max_user_namespaces`)? That decides whether rootless buildkitd is possible.
9. Does anything outside `services/rows` patch Fleets in `arc-runners` under a rows launcher identity, which the §3 item 1 guard would now refuse?

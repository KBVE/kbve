# kube-policy

Checks for the manifests of a kube tree, run before Argo CD syncs them, and for the copies
of Cloudflare's address ranges. They render the Argo CD Applications the way Argo's repo
server does and fail a change that a Kyverno `Deny` policy would refuse at admission.

## The kube tree

The checks read the kube tree: `kube/` at the selected workspace root, or the repository-relative
directory that `KUBE_POLICY_DIR` names (an absolute path or one with `..` is refused). Without
`KUBE_POLICY_WORKSPACE`, the selected root is this checkout.

A check whose default tree is missing in this checkout prints

```text
SKIP <check>: kube does not exist in this checkout; set KUBE_POLICY_DIR to check another tree
```

and passes, so the unit tests, which need no tree, keep running. A missing tree in an explicitly
selected workspace, or one named by the variable or by a directory argument, is an error, not a
skip.

### Opt-in local workspace

Set `KUBE_POLICY_WORKSPACE` to an existing absolute local directory **separate from**
the GitHub checkout to read a user-owned tree in place, without copying it:

```sh
KUBE_POLICY_WORKSPACE=/home/operator/policy-workspace KUBE_POLICY_DIR=deploy/kube \
    moon run kube-policy:check
```

`KUBE_POLICY_DIR` remains relative, defaults to `kube`, and still rejects absolute paths
and `..`. Empty, relative, missing, filesystem-root, symlink, or overlapping workspace
roots are rejected. Trees, local Application sources and value references cannot escape
the workspace through paths or symlinks. A missing explicitly selected workspace tree
always fails; it never falls back to the GitHub checkout.

Rendering, standalone checks, tree-dependent unit tests and alert scripts use that
workspace. Cloudflare's manifest checks use it too, but code copies and the canonical
range list are still checked in GitHub, not in the external source. Unknown copies
inside the selected tree are checked even if the workspace has no Git repository.
Relative `KUBE_POLICY_OPEN_HOSTS` files resolve in the workspace, and must stay inside it. If
unset, the checker uses this checkout's `open-hosts.txt` when present, including while reading
an external tree. Set the variable to a workspace-relative file when that tree needs its own
host exceptions.

With an external workspace `check.sh` defaults to **all** Applications even in a GitHub
pull request. Explicit `--changed <sha>` uses only the selected workspace's Git history;
the workspace must itself be the Git root and the base must resolve there. Changes
outside the kube tree are included, so local sources elsewhere in the workspace are
not missed. Git directory overrides (`GIT_DIR`, `GIT_WORK_TREE`, `GIT_COMMON_DIR`) are
rejected for this mode. With the option unset, checkout and absent-tree behavior is unchanged.

Running rendering later can contact chart registries or clone **untrusted Application
URLs**, and helm/kustomize can access the network. Run only trusted inputs with suitable
network isolation. Output and failure messages can contain source data: keep them and
rendered artifacts local, never attach them to public CI, commits or PRs. The option
does not enable cluster access; `api-versions` remains a separate, manually run cluster
operation. Tool installation and live Cloudflare checks retain their existing network
behavior.

## Tasks

- `test`: the unit tests (`test_*.py`). The ones that read scripts of the tree skip without it.
- `check`: the five standalone checks below as deps, then `check.sh`, which renders the apps and applies the policies.
- `shared-ip`: every LoadBalancer on one Cilium sharing-key states the same traffic policy.
- `gateway-log`: no Envoy Gateway proxy logs a query string or a credential header.
- `lfs-gc`: Forgejo's `gc_lfs` stays off (GitLab #480).
- `pg-extensions-check`: the database's extensions come from migrations alone (GitLab #574).
- `cloudflare-ranges-check`: every copy of Cloudflare's ranges equals `cloudflare-ranges.txt`.
- `cloudflare-ranges-live`: the same, and that `cloudflare-ranges.txt` is what Cloudflare publishes. Needs the network.
- `rabbitmq-alerts-test`, `vibeshine-alerts-test`, `longhorn-alerts-test`: promtool over a PrometheusRule of the tree. Needs promtool or docker.
- `api-versions`: snapshots a cluster's API versions into `api-versions.txt`. Needs kubectl.

```sh
moon run kube-policy:test
moon run kube-policy:check                      # a pull request against its base, else every app
moon run kube-policy:check -- --all             # every app
moon run kube-policy:check -- --changed <sha>   # the apps a change since <sha> reaches
KUBE_POLICY_DIR=deploy/kube moon run kube-policy:check
```

The CI plan runs the tasks named `test` and `check`, so `check` has the standalone checks as
its deps. `check.sh` needs helm, kustomize (or kubectl) and kyverno on `PATH`; in GitHub
Actions it runs `install-tools.sh`, which downloads them (Linux x86-64) and checks each
archive against a pinned sha256. Helm and kustomize are the versions Argo's repo server
runs, kyverno the cluster's: change a version together with its sum.

The alert tests and `api-versions` are run by hand (`runInCI: false`).
`cloudflare-ranges-live` can also be run by hand; GitHub's `cloudflare-ranges.yml` runs the
live check daily from the default branch. Without a kube tree, it checks only the copies in code.

## Environment

- `KUBE_POLICY_DIR`: the kube tree, relative to the selected workspace root. Default `kube`.
- `KUBE_POLICY_WORKSPACE`: explicit absolute local workspace root; when set, tree paths
  are relative to it rather than the GitHub checkout.
- `KUBE_POLICY_OPEN_HOSTS`: optional file of hostnames exempt from the Cloudflare limit, one per line; `#` starts a comment. With no value, use the checkout's `open-hosts.txt` when present. Relative explicit paths resolve inside `KUBE_POLICY_WORKSPACE` when selected.
- `KUBE_POLICY_REPO`: what an Application's `repoURL` must end with, ignoring case, a trailing `/` and `.git`, for its source to be this repository. Default `github.com/kbve/kbve`; a tree whose Applications still name another home sets it to that, as `moon.yml` does until Argo reads this repository.
- `KUBE_POLICY_TOOLS`: the directory `install-tools.sh` puts helm, kustomize and kyverno in. Default a new temporary one.

## Cloudflare's ranges

`cloudflare-ranges.txt` is the list Cloudflare publishes at <https://www.cloudflare.com/ips>.
A range missing from a copy refuses visitors; one too many lets others pass as Cloudflare.
`cloudflare_ranges.py` compares these copies with it and fails on any difference:

- `crates/jedi/src/auth/client_ip.rs` and `crates/shieldwall/src/client_ip.rs`
- `services/functions/deno/functions/_shared/ratelimit.ts`
- the policies of the kube tree, when there is one, which must also admit Cloudflare in every
  `cloudflare-only.yaml` and limit, or list in `KUBE_POLICY_OPEN_HOSTS`, every name on the gateway

It fails as well on a file that names the ranges where it cannot read them, so that a new copy
is taught to the check rather than missed. Without the kube tree it compares the copies in code.

## Issue numbers

`GitLab #NNN` in these files is an issue of the project's former GitLab home, not of this
repository.

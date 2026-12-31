# kube-policy

Checks for the manifests of a kube tree, run before Argo CD syncs them, and for the copies
of Cloudflare's address ranges. They render the Argo CD Applications the way Argo's repo
server does and fail a change that a Kyverno `Deny` policy would refuse at admission.

## The kube tree

The checks read the kube tree: `kube/` at the repository root, or the repository-relative
directory that `KUBE_POLICY_DIR` names (an absolute path or one with `..` is refused).

`apps/kube` is an older copy of a different layout, and nothing here points at it. A check whose default tree is missing prints

```text
SKIP <check>: kube does not exist in this checkout; set KUBE_POLICY_DIR to check another tree
```

and passes, so the unit tests, which need no tree, keep running. A tree named on purpose, by
the variable or by a directory argument, that does not exist is an error, not a skip.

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

- `KUBE_POLICY_DIR`: the kube tree, relative to the repository root. Default `kube`.
- `KUBE_POLICY_OPEN_HOSTS`: a file of hostnames exempt from the Cloudflare limit, one per line, `#` starts a comment. Every other name on the gateway must be limited. The tasks and the daily workflow name `open-hosts.txt`. Without it two made-up names stand in.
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

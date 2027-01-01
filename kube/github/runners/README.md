# GitHub Kubernetes runners

Argo CD reads this configuration from GitHub `main`. The `arc-controller`
application installs ARC 0.15.1 in `arc-systems`;
the `arc-runners` application registers one organization-scoped scale set named
`arc-runner-set` in the `kbve-main-cluster` runner group. The group allows only
`KBVE/kbve` and selected workflows on `refs/heads/main`. Its job pods use
`ghcr.io/kbve/kbve/runner:0.1.0`, have no
Kubernetes service account token or Docker daemon, and can reach public HTTPS
and `buildkitd` only. Pull-request checks stay on GitHub-hosted runners.
Argo CD pulls the public charts from a repository registered in
`kube/argocd/manifests/arc-chart-repository.yaml`.

The organization runner group `kbve-main-cluster` must allow public repository
`KBVE/kbve` alone and restrict workflows to
`KBVE/kbve/.github/workflows/arc-runner-smoke.yml@refs/heads/main` before this
scale set is deployed. Add other reviewed main workflows to the allowlist only
when their cluster jobs are ready.

The kbve.com build workflow is also allowed on protected `main`. Its runner pod
reads the BuildKit endpoint from `arc-runners/buildkit-endpoint`. A SealedSecret
restores the value in `arc-systems`, and External Secrets copies it into
`arc-runners`; the value is not stored in GitHub Actions secrets.

## Credential

The pre-migration ARC credential is already sealed in
`kube/github/controller/manifests/sealed-github-arc-token.yaml`. The Sealed
Secrets controller restores `arc-systems/github-arc-token`. External Secrets
then copies its `github_token` into `arc-runners/github-arc-token`, which the
scale set references. The cluster still retains its old sealing keys.

The PAT may have been revoked during the GitLab migration. Check scale-set
registration after syncing; if authentication fails, rotate the PAT and reseal
it under the same name and namespace. Never put the plaintext token in Git.

## Verify

```sh
kubectl -n arc-systems rollout status deployment/arc-controller-gha-rs-controller
kubectl -n arc-systems get sealedsecret/github-arc-token secret/github-arc-token
kubectl -n arc-runners get externalsecret/github-arc-token secret/github-arc-token
kubectl -n arc-runners get autoscalingrunnerset,autoscalinglistener,ephemeralrunner
kubectl -n arc-runners get pods -l actions.github.com/scale-set-name=arc-runner-set
```

The scale set should appear in the KBVE organization Settings → Actions → Runner groups. With
`minRunners: 0`, no job pod is expected until a trusted `main` job requests
`runs-on: arc-runner-set`. Dispatch a main-only smoke job to check registration,
the published runner image, and `buildctl`. The scale set stays at one runner
until image builds are moved over and its effect on the cluster is measured.

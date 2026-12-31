# rentearth — Kubernetes

`rentearth.com`, served by `rentearth-web`: the Astro site in
`apps/rentearth/web/astro` behind the axum in `apps/rentearth/web/server`, one
image from `registry.gitlab.com/kbve/workspace/rentearth-web`. Its version is
`docs/project/rentearth.mdx`; a release repoints
`rentearth-web-deployment.yaml` (see `tools/version-sync`).

| File | Purpose |
| ---- | ------- |
| `application.yaml` | ArgoCD `Application` for `kube/rentearth/manifests` |
| `manifests/rentearth-serviceaccount.yaml` | `rentearth-sa` (the pod's, no token) and `rentearth-external-secrets` |
| `manifests/rentearth-web-deployment.yaml` | the Deployment and its ClusterIP Service on 8080 |
| `manifests/rentearth-httproute.yaml` | `rentearth.com` and `www.rentearth.com` on `kbve-gateway` |
| `manifests/cloudflare-only.yaml` | SecurityPolicy: a request that did not come through Cloudflare gets 403 |
| `manifests/rentearth-certificate.yaml` | the TLS certificate the gateway listener serves |
| `manifests/rentearth-reference-grant.yaml` | lets the gateway in `kbve` read that certificate |

The pull secret `gitlab-registry` reaches this namespace through the
`ClusterExternalSecret` in `kube/gitlab/system/manifests/registry-distribution.yaml`.

`axum-rentearth`, the download page for the earlier Unreal client, ran here
until its ghcr.io image could no longer be pulled (#84).

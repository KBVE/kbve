# supportdate — Kubernetes Deployment

Single-Deployment service. No backend secrets — no ExternalSecret, no SealedSecret, no Reloader integration. Public traffic flows in via `kbve-gateway` (HTTPRoute).

## Manifests

| File                                    | Purpose                                                                                             |
| --------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `application.yaml`                      | ArgoCD `Application` pointing at `kube/supportdate/manifests`                                      |
| `manifest/kustomization.yaml`           | Kustomize index                                                                                     |
| `manifest/supportdate-serviceaccount.yaml` | `supportdate-sa` (used by the pod)                                                                     |
| `manifest/supportdate-deployment.yaml`     | `supportdate-deployment` + `supportdate-service` (ClusterIP)                                              |
| `manifest/httproute.yaml`               | HTTPRoute attaching the service to `kbve-gateway`                                                   |
| `manifest/www-redirect-httproute.yaml`  | HTTPRoute: `www.supportdate.com` answers 301 to `https://supportdate.com`, path and query kept            |
| `manifest/cloudflare-only.yaml`         | SecurityPolicy on both routes: a request that did not come through Cloudflare gets 403              |
| `manifest/certificate.yaml`             | `supportdate-tls` and `supportdate-www-tls`, one per name, so a failure of one leaves the other           |

## Hardening

The Deployment runs under a restricted PodSecurity profile:

- `runAsNonRoot: true`, UID/GID `10001`. The image, `registry.gitlab.com/kbve/workspace/supportdate-web`, runs that way with a read-only root and a writable `/tmp`.
- `readOnlyRootFilesystem: true` with a 64Mi `emptyDir` mounted at `/tmp` for scratch
- `allowPrivilegeEscalation: false`, all Linux capabilities dropped
- `seccompProfile: RuntimeDefault`
- Dedicated `supportdate-sa` ServiceAccount with `automountServiceAccountToken: false` at both the SA and pod level. The pod no longer rides on the `default` SA. The pod does not call the kube API, so the projected token is unused weight.
- CPU/memory `requests` and `limits` set so the kubelet enforces a cgroup; bursts cap at `200m / 256Mi`.

## Reloader integration

Not applicable — the Deployment has no Secret or ConfigMap references, so there is nothing for Reloader to watch. The pod template keeps a static `rollout-restart` annotation so a manual rollout can still be forced by bumping the timestamp if a redeploy is needed without changing the image tag.

## TLS

cert-manager issues one certificate per name from `letsencrypt-http` (HTTP-01 over the gateway's plain `http` listener): `supportdate-tls` for `supportdate.com` and `supportdate-www-tls` for `www.supportdate.com`. Each has its own listener on `kbve-gateway`, which reads the Secret through `reference-grant.yaml`.

## ArgoCD

- App: `supportdate` (source: `kube/supportdate/manifests`)
- Sync: automated with prune + selfHeal
- Managed by `kube-root` app-of-apps

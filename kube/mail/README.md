# mail — Kubernetes Deployment

The successor to [`herbmail`](../herbmail/README.md), and the only mail API in the cluster. Same axum surface (`/mail/*` plus the Stalwart ingest hook), without the bundled Astro site, and with a real CORS allowlist instead of `CorsLayer::permissive()`.

**It has no hostname of its own, deliberately.** There is no `HTTPRoute` and no `Certificate` here. Each site's own route sends `/mail` across namespaces to `mail-service:5600` — `herbmail-route`, meme.sh's and rareicon's do — and the `reference-grant*.yaml` files are this side consenting to that, one entry per consuming namespace. A site reaching its mailbox on its own origin is what keeps the session bearer from crossing one, and what keeps this service off the public internet under a name of its own.

## Manifests

| File                                | Purpose                                                                         |
| ----------------------------------- | ------------------------------------------------------------------------------- |
| `application.yaml`                  | ArgoCD `Application` pointing at `kube/mail/manifests`                      |
| `manifest/kustomization.yaml`       | Kustomize index                                                                 |
| `manifest/mail-serviceaccount.yaml` | `mail-external-secrets` (used by ExternalSecrets) + `mail-sa` (used by the pod) |
| `manifest/mail-externalsecret.yaml` | SecretStore + ExternalSecret rendering `supabase-shared` from kilobase          |
| `manifest/mail-deployment.yaml`     | `mail-deployment` (axum, port 5600) + `mail-service` (ClusterIP)                |
| `seal-stalwart-hook-secret.sh`      | Seals `stalwart-hook-secret` into **this** namespace                            |

## Enabling it

The Application is listed in `kube/kustomization.yaml`. To stand it up again from nothing:

1. Release the crate so the image and tag exist (`services/mail/version.toml`, then the tag pipeline writes the pin into `mail-deployment.yaml` via `KUBE_DEPLOYMENT_YAMLS`). The image lands in `registry.gitlab.com/kbve/workspace/mail`, which is private; the pod pulls it with the `gitlab-registry` secret, which `kube/gitlab/system/manifests/registry-distribution.yaml` delivers to the namespaces it lists, `mail` among them.
2. Make sure `- mail/application.yaml` is listed in `kube/kustomization.yaml`.
3. Run `./seal-stalwart-hook-secret.sh` and add the output to `manifest/kustomization.yaml`. SealedSecrets are scoped per namespace + name, so a blob sealed for another namespace **cannot** be reused here. Until a secret exists, `/hooks/stalwart` answers 503 and the rest of the service runs fine.

   The token has to be the value Stalwart presents, or inbound mail answers 401. The script defaults to copying the live `herbmail/stalwart-hook-secret`, or `mail/stalwart-hook-secret` once herbmail is gone, for that reason; pass `STALWART_HOOK_SECRET` only when deliberately rotating, and rotate Stalwart's side in the same change.

## Cross-namespace RBAC

`mail-external-secrets` is a subject on the `kilobase-secrets-reader-for-discord` RoleBinding in `kube/kilobase/manifests/cross-namespace-rbac.yaml`. Without that entry the ExternalSecret cannot read `supabase-jwt` and `supabase-shared` is never rendered, which shows up as every `/mail` route returning 401.

## Hardening

Matches herbmail: non-root (10001), read-only root filesystem, all capabilities dropped, `RuntimeDefault` seccomp, no service-account token mounted, `/tmp` as a 64Mi `emptyDir`.

# mail — Kubernetes Deployment

The successor to [`herbmail`](../herbmail/README.md). Same axum API surface (`/mail/*` plus the Stalwart ingest hook), without the bundled Astro site, and with a real CORS allowlist instead of `CorsLayer::permissive()`.

**Nothing here takes herbmail down.** There is deliberately no `HTTPRoute` and no `Certificate`: `herbmail.com` keeps resolving to `herbmail-service`, and this Deployment is reachable only in-cluster at `mail-service.mail.svc.cluster.local:5600`. The cutover is a later, separate change that flips the existing route's `backendRef`.

## Manifests

| File                                | Purpose                                                                         |
| ----------------------------------- | ------------------------------------------------------------------------------- |
| `application.yaml`                  | ArgoCD `Application` pointing at `apps/kube/mail/manifest`                      |
| `manifest/kustomization.yaml`       | Kustomize index                                                                 |
| `manifest/mail-serviceaccount.yaml` | `mail-external-secrets` (used by ExternalSecrets) + `mail-sa` (used by the pod) |
| `manifest/mail-externalsecret.yaml` | SecretStore + ExternalSecret rendering `supabase-shared` from kilobase          |
| `manifest/mail-deployment.yaml`     | `mail-deployment` (axum, port 5600) + `mail-service` (ClusterIP)                |
| `seal-stalwart-hook-secret.sh`      | Seals `stalwart-hook-secret` into **this** namespace                            |

## Enabling it

The Application is commented out in `apps/kube/kustomization.yaml` because no `ghcr.io/kbve/mail:<version>` image is published yet. Order of operations:

1. Release the crate so the image and tag exist (`services/mail/version.toml`, then the tag pipeline writes the pin into `mail-deployment.yaml` via `KUBE_DEPLOYMENT_YAMLS`).

   **A package's first publish lands private.** GitHub defaults new packages to private, nothing in the release pipeline changes that, and no deployment in this repo carries an `imagePullSecrets` — every other `ghcr.io/kbve/*` image is public, so the cluster pulls anonymously. A private one fails as `ImagePullBackOff` with `failed to fetch anonymous token: 401 Unauthorized`, which reads like a broken image rather than a permissions setting.

   There is no REST endpoint for container package visibility, so this is a one-time manual step per new package: **Package settings → Change visibility → Public**. The pod recovers on its next backoff retry; no redeploy.

   Note that `docker manifest inspect` does **not** catch this. A developer's local Docker is logged into ghcr, so the image resolves for them and fails for the cluster.
2. Uncomment `- mail/application.yaml` in `apps/kube/kustomization.yaml`.
3. Run `./seal-stalwart-hook-secret.sh` and add the output to `manifest/kustomization.yaml`. SealedSecrets are scoped per namespace + name, so herbmail's existing blob **cannot** be reused here — it will not decrypt in the `mail` namespace. Until a secret exists, `/hooks/stalwart` answers 503 and the rest of the service runs fine.

   The token has to be the *same* value herbmail holds: Stalwart presents one bearer to whatever the hook URL resolves to, so a different secret here means inbound mail starts answering 401 the moment the route moves. The script defaults to reading the live `herbmail/stalwart-hook-secret` for exactly that reason; pass `STALWART_HOOK_SECRET` only when deliberately rotating, and rotate Stalwart's side in the same change.

## Cross-namespace RBAC

`mail-external-secrets` is a subject on the `kilobase-secrets-reader-for-discord` RoleBinding in `apps/kube/kilobase/manifests/cross-namespace-rbac.yaml`. Without that entry the ExternalSecret cannot read `supabase-jwt` and `supabase-shared` is never rendered, which shows up as every `/mail` route returning 401.

## Hardening

Matches herbmail: non-root (10001), read-only root filesystem, all capabilities dropped, `RuntimeDefault` seccomp, no service-account token mounted, `/tmp` as a 64Mi `emptyDir`.

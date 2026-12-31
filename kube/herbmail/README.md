# herbmail — Kubernetes Deployment

`herbmail.com` and `www.herbmail.com`, through the Cilium `kbve-gateway` in the `kbve` namespace via an `HTTPRoute`. That route is split: `/mail` goes to `mail-service` in the `mail` namespace, everything else to `herbmail-web` here.

## One API, not one per site

`herbmail-deployment` is the axum that used to be both halves — it served the Astro site *and* answered `/mail/*`. Nothing routes to it any more. `services/mail` answers `/mail` for every surface that sends mail, so rareicon.com gets a mailbox by adding a rule and a ReferenceGrant rather than by standing up a second copy of the API against the same database.

Splitting at the gateway rather than in the client is what keeps the browser same-origin: the site fetches `/mail/inbox` as a relative path, the Supabase bearer never crosses an origin, and there is no CORS allowlist to update before a new site can read a mailbox.

`herbmail-deployment` stays listed while the split is watched, because it is the rollback — one `backendRef` away from being the whole site again. Removing it is its own change, and takes `herbmail-externalsecret.yaml` and the sealed hook secret with it.

### Still to do by hand

Stalwart's MtaHook URL is Stalwart's own database setting, not a file in this tree. It still posts to `http://herbmail-service.herbmail.svc.cluster.local:4321/hooks/stalwart`, and must be repointed at `http://mail-service.mail.svc.cluster.local:5600/hooks/stalwart` in the webadmin before `herbmail-deployment` is removed — otherwise inbound mail stops landing. `kube/mail` already carries the same token resealed for its namespace. See `kube/stalwart/README.md`.

## Manifests

| File                                              | Purpose                                                                                    |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `application.yaml`                                | ArgoCD `Application` pointing at `kube/herbmail/manifests`                             |
| `manifest/kustomization.yaml`                     | Kustomize index                                                                            |
| `manifest/herbmail-serviceaccount.yaml`           | `herbmail-external-secrets` (used by ExternalSecrets) + `herbmail-sa` (used by the pod)    |
| `manifest/herbmail-externalsecret.yaml`           | SecretStore + ExternalSecret rendering `supabase-shared` from kilobase                     |
| `manifest/gitlab-registry-externalsecret.yaml`    | The pull credential for `registry.gitlab.com/kbve/workspace/herbmail-web`                  |
| `manifest/herbmail-deployment.yaml`               | `herbmail-deployment` (axum, unrouted) + `herbmail-service` (ClusterIP)                    |
| `manifest/herbmail-web-deployment.yaml`           | `herbmail-web-deployment` (Caddy) + `herbmail-web-service` (ClusterIP)                     |
| `manifest/httproute.yaml`                         | HTTPRoute attaching `/mail` to `mail-service` and `/` to `herbmail-web-service`            |
| `manifest/cloudflare-only.yaml`                   | SecurityPolicy on both routes: a request that did not come through Cloudflare gets 403     |
| `manifest/certificate.yaml`                       | cert-manager `Certificate` minting `herbmail-tls` via the `letsencrypt-http` ClusterIssuer |
| `manifest/reference-grant.yaml`                   | Lets `kbve-gateway` (in `kbve`) read the `herbmail-tls` Secret living in this namespace    |

The grant in the other direction — this namespace's route reaching `mail-service` — is `kube/mail/manifests/reference-grant.yaml`, written on the side that consents.

## Hardening

The Deployment runs under a restricted PodSecurity profile:

- `runAsNonRoot: true`, UID/GID `10001` (matches the binary owner set by `--chown=10001:10001` in `apps/herbmail/api/Dockerfile`)
- `readOnlyRootFilesystem: true` with a 64Mi `emptyDir` mounted at `/tmp` for scratch
- `allowPrivilegeEscalation: false`, all Linux capabilities dropped
- `seccompProfile: RuntimeDefault`
- Dedicated `herbmail-sa` ServiceAccount carries `automountServiceAccountToken: false`; the pod spec re-states the field so any future template binding the SA inherits the safe default. The pod does not call the kube API.
- CPU/memory `requests` and `limits` set so the kubelet enforces a cgroup; bursts cap at `2 CPU / 1 GiB`.

## Reloader integration

The Deployment carries `reloader.stakater.com/auto: "true"`. Stakater Reloader rolls the workload whenever `supabase-shared` rotates — the ExternalSecret refreshes that Secret hourly from the kilobase JWT/db source, so any Supabase rotation now propagates without a manual `kubectl rollout restart`.

## TLS

The `Certificate` resource in `certificate.yaml` mints `herbmail-tls` for both `herbmail.com` and `www.herbmail.com` via the cluster's `letsencrypt-http` ClusterIssuer, and `reference-grant.yaml` lets `kbve-gateway` read the Secret across namespaces. The previous setup relied on cert-manager's ingress-shim seeing a `cert-manager.io/cluster-issuer` annotation on `nginx-ingress.yaml`, but that file was never listed in `kustomization.yaml`, so the Ingress never reached the cluster and no Certificate resource was ever created. The result was a `herbmail-tls` Secret stranded at 79 days old with no renewal path. `nginx-ingress.yaml` has been removed; the explicit Certificate + ReferenceGrant pair (mirroring `kube/chuckrpg/manifests/certificate.yaml`) is the single source of truth.

## ArgoCD

- App: `herbmail` (source: `kube/herbmail/manifests`)
- Sync: automated with prune + selfHeal
- Managed by `kube-root` app-of-apps

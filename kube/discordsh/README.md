# discordsh — Kubernetes Deployment

Discord-side surface for the KBVE world. Three workloads run side by side:

- `discordsh-web` — the site (`registry.gitlab.com/kbve/workspace/discordsh-web`), built by this workspace from `apps/discordsh/web`: the Astro output and the axum that serves it on port 4321. A Deployment, not a StatefulSet, because it holds nothing between requests.
- `kbve-ballot` — votes, listings and the owner dashboard's API, built from `services/ballot`, reached at `/api/v1/ballot`.
- `discordsh-bot` — the Rust Discord bot (`registry.gitlab.com/kbve/workspace/discordsh-bot`), built from `apps/discordsh/bot`, that listens on port 4322 for health and pulls its `DISCORD_TOKEN` at runtime from Supabase Vault using the namespace-scoped service-role key.

The bot uses the `discordsh-config` ConfigMap, `discordsh-redis-secret`, and `discordsh-supabase-shared` Secret, and reaches Redis (`redis-master.redis.svc.cluster.local:6379`), the IRC bridge (`ergo-irc-service.irc.svc.cluster.local:6667`), and Supabase Kong (`kong.kilobase.svc.cluster.local:8000`) over in-cluster DNS.

## Manifests

| File                                     | Purpose                                                                                                                 |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `application.yaml`                       | ArgoCD `Application` pointing at `kube/discordsh/manifests`                                                         |
| `manifest/namespace.yaml`                | `discordsh` namespace                                                                                                   |
| `manifest/configmap.yaml`                | `discordsh-config` runtime configuration                                                                                |
| `manifest/discordsh-externalsecret.yaml` | ExternalSecret pulling Redis / Supabase credentials into the namespace                                                  |
| `manifest/web-deployment.yaml`           | `discordsh-web` Deployment (this workspace's site image) + its ClusterIP Service                                         |
| `manifest/discordsh-bot-deployment.yaml` | `discordsh-bot` StatefulSet (Rust bot) + headless Service                                                               |
| `manifest/httproute.yaml`                | Gateway API HTTPRoute — `/api/v1/ballot` to `kbve-ballot-service`, everything else to `discordsh-web-service`                        |
| `manifest/cloudflare-only.yaml`          | SecurityPolicy: a request that did not come through Cloudflare gets 403                                                              |
| `manifest/ingress.yaml`                  | Ingress for the public hostname                                                                                         |
| `manifest/rbac.yaml`                     | `discordsh-sa` (pod SA) + cross-namespace Roles/Bindings for `discordsh-external-secrets` SA + Redis-side NetworkPolicy |

## Hardening

The bot's StatefulSet and its container run under a restricted PodSecurity profile:

- `runAsNonRoot: true`, UID/GID `10001` (matches the binary owner set by `--chown=10001:10001` in `apps/discordsh/bot/Dockerfile`)
- `readOnlyRootFilesystem: true` with a 64Mi `emptyDir` mounted at `/tmp` for scratch (the bot's image-rendering paths stage to `/tmp`)
- `allowPrivilegeEscalation: false`, all Linux capabilities dropped
- `seccompProfile: RuntimeDefault`
- `discordsh-sa` ServiceAccount carries `automountServiceAccountToken: false`; the pod spec re-states the same so any future template binding the SA inherits the safe default (the pods do not call the kube API)
- CPU/memory `requests` and `limits` set on every container so the kubelet enforces a cgroup; bursts cap at `500m / 512Mi`

## Reloader integration

The bot's StatefulSet carries `reloader.stakater.com/auto: "true"`. Stakater Reloader watches the workload-level annotation and rolls the StatefulSet whenever any referenced ConfigMap or Secret changes. The covered surface includes:

- `discordsh-config` (envFrom)
- `discordsh-redis-secret` (envFrom)
- `discordsh-supabase-shared` (envFrom + `secretKeyRef` for the Supabase service-role key)

The bot resolves `DISCORD_TOKEN` at runtime from Supabase Vault, so it does not need a Secret reference for that token specifically — but a rotation of the service-role key (which authenticates the Vault read) still rolls the bot, which is the desired behavior.

## ArgoCD

- App: `discordsh` (source: `kube/discordsh/manifests`)
- Sync: automated with prune + selfHeal
- Managed by `kube-root` app-of-apps

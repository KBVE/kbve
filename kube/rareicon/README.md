# RareIcon — Kubernetes

The website. `rareicon-web` — the Astro build and the axum serving it, one
image, built by `apps/rareicon/ci.yml` and published to this workspace's own
registry.

The game server is not here. It is a Fleet under `kube/agones/rareicon`, in
this same namespace, on its own version and its own release cadence.

## Domains

| Domain             | Serves                     | Proxy      | TLS                            |
| ------------------ | -------------------------- | ---------- | ------------------------------ |
| `rareicon.com`     | the site                   | Cloudflare | Let's Encrypt via cert-manager |
| `api.rareicon.com` | the same pod, same routes  | Cloudflare | Let's Encrypt via cert-manager |

Both route through the shared Cilium gateway (`kbve-gateway`, in the `kbve`
namespace). Cloudflare terminates public TLS at the edge; the origin carries
cert-manager certs so the mode can be Full/Strict. ACME challenges resolve
because Cloudflare proxies HTTP through to the gateway.

`api.rareicon.com` is a second hostname on the same Service, not a second
service. The catalog JSON is part of the static build -- `/api/icons.json` and
friends are files -- so there is nothing behind it that the apex does not
already serve.

## Manifests

| File                   | Resources                                                        |
| ---------------------- | ---------------------------------------------------------------- |
| `namespace.yaml`       | the `rareicon` namespace                                         |
| `deployment.yaml`      | `rareicon-deployment` + `rareicon-service`                        |
| `httproute.yaml`       | HTTPRoutes for `rareicon.com` and `api.rareicon.com`             |
| `cloudflare-only.yaml` | SecurityPolicy on both: only Cloudflare may ask, others get 403  |
| `certificate.yaml`     | TLS certs for both hostnames                                     |
| `reference-grant.yaml` | lets `kbve-gateway` read those secrets from this namespace       |
| `gitlab-registry-externalsecret.yaml` | copies the registry pull credential into this namespace |

## The pull secret

The image is in a private registry, so the pod carries
`imagePullSecrets: gitlab-registry`. The kubelet reads a pull secret only from
the pod's own namespace, so ESO copies it in -- see
`gitlab-registry-externalsecret.yaml`. The upstream is the SealedSecret in
`kube/gitlab/system`; nothing here holds a credential.

It lives in this app rather than with the Fleet that first needed it, because
this app owns `namespace.yaml`. Namespace-scoped plumbing belongs to whoever
creates the namespace. While it sat in `kube/agones/rareicon`, the website
could not pull its own image unless a second ArgoCD Application existed -- and
that one had never been created, because `kube-root` is manual-sync. The
symptom was `rareicon-web:0.1.1` in ImagePullBackOff for hours with the old pod
still serving, which is the failure mode `maxUnavailable: 0` is there to make
survivable rather than invisible.

The Fleet in `kube/agones/rareicon` deploys into this same namespace and uses
the same secret.

## Releases

A bump to `apps/rareicon/web/server/version.toml` builds and publishes the
image; the `rareicon-web-deploy` job then writes that tag into
`deployment.yaml` and ArgoCD rolls it. Nobody edits the tag by hand -- see
`tools/version-sync`, and `docs/project/rareicon-web.mdx` for the frontmatter
that says which manifest this is.

`maxUnavailable: 0` with one replica means the running pod is never torn down
until its replacement reports Ready. A tag that cannot be pulled leaves the
rollout waiting rather than the site down.

## ArgoCD

- App: `rareicon`, source `kube/rareicon/manifests`, registered in
  `kube/kustomization.yaml`
- Automated sync with prune

## The edge cache, which is not configured

The game is the heaviest thing this origin serves and the only thing the edge
does not hold. `/play/build/*` answers `cf-cache-status: DYNAMIC`, so roughly
ten megabytes per player is pulled through one pod with a 256Mi limit, every
load, from every player.

This is dashboard state, not manifest state. Cloudflare is used here for DNS
and for cert-manager's DNS-01 challenge, and nothing in this repo describes
zone settings, so the three things below have to be done by hand and are
written down because that makes them reviewable rather than remembered.

**1. Cache the build directory.** A cache rule matching
`http.request.uri.path contains "/play/build/"`, set to *Eligible for cache*
with *Respect origin TTLs*. Respecting the origin matters and is the part
worth getting right: the server already says what each file deserves --
`immutable` for the content-hashed glue and module, `must-revalidate` for
`build.json`, which is the pointer that names them. See `cache_headers` in
`apps/rareicon/web/server/src/http.rs`. An *Override* TTL here would cache the
pointer too and reintroduce, at the edge, exactly the mismatched-pair bug the
hashing removed.

Note that `.wasm` is not in Cloudflare's default cacheable extension list, so
without a rule the module is never cached whatever the origin says.

**2. Turn off Rocket Loader and Email Obfuscation for `/play/*`.** Both work
by injecting a script into the response. The page is served cross-origin
isolated (COOP `same-origin`, COEP `require-corp`), and an injected script
that does not satisfy CORP is blocked -- which does not degrade the page, it
stops `SharedArrayBuffer` from existing and takes the threaded build with it.

**3. Purge on release.** Nothing purges the zone when a new version ships.
With content-hashed filenames a stale cache is no longer *wrong* -- the names
differ, so a new build simply misses -- but `build.json` and `/play/index.html`
sit at fixed names and are what a player reaches first.

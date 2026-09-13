---
title: services/api
description: APIs that belong to no single product and are called by several
services:
    - dir: gate/
      tech: Rust, Axum
      role: Auth reverse-proxy sidecar — fronts n8n, grafana, studio, forgejo, longhorn and argocd with Supabase JWT validation.
---

# services/api

APIs shared across platforms. The test for this directory is the caller list: a
service belongs here when more than one product — the web frontend, the desktop
app, the mobile app, the cluster's own tooling — talks to it, and it is not the
backend *of* any one of them.

That is why the axum services under `apps/` have not moved. `axum-kbve` serves
kbve.com, `herbmail-api` serves herbmail, `discordsh-api` serves discord.sh:
each is one product's own backend and belongs beside it. `gate` is the first
service that fails that description — six cluster deployments run it as a
sidecar and none of them owns it.

Moon ids and image names are independent of this path. `gate` is still the
`kbve-gate` project publishing `ghcr.io/kbve/kbve-gate`, so the kube manifests
that pin that tag were untouched by the move.

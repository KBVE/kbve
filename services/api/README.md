---
title: services/api
description: APIs that belong to no single product and are called by several
services:
    - dir: gate/
      tech: Rust, Axum
      role: Auth reverse-proxy sidecar — fronts n8n, grafana, studio, forgejo, longhorn and argocd with Supabase JWT validation.
    - dir: mc/
      tech: Rust, Axum
      role: kbve.com's /api/v1/mc — the lot market, the online player list and the skin texture proxy.
    - dir: osrs/
      tech: Rust, Axum
      role: kbve.com's /api/v1/osrs — Grand Exchange prices cached from the OSRS Wiki.
    - dir: profile/
      tech: Rust, Axum, Askama
      role: kbve.com's /@{user} pages and /api/v1/{profile,me}, rendered with the site's own templates.
---

# services/api

APIs shared across platforms. The test for this directory is the caller list: a
service belongs here when more than one product — the web frontend, the desktop
app, the mobile app, the cluster's own tooling — talks to it, and it is not the
backend *of* any one of them.

That is why most axum services under `apps/` have not moved. `axum-kbve` serves
kbve.com, `herbmail-api` serves herbmail, `discordsh-api` serves discord.sh:
each is one product's own backend and belongs beside it. `gate` is the first
service that fails that description — six cluster deployments run it as a
sidecar and none of them owns it.

Moon ids and image names are independent of this path. `gate` is still the
`kbve-gate` project publishing `registry.gitlab.com/kbve/workspace/kbve-gate`, so the kube manifests
that pin that tag were untouched by the move.

## axum-kbve, split by domain

kbve.com's backend is the exception, and on purpose. axum-kbve grew into one
binary holding a game server, a BBS, fourteen dashboard proxies and the site's
API, so instead of moving it whole it is taken apart, one domain per
service, each owning its routes in `kube/kbve/manifests/kbve-gateway.yaml`:

| Service               | Routes                                                         |
| --------------------- | -------------------------------------------------------------- |
| `services/api/mc`      | `/api/v1/mc/{lots,players,textures}`                           |
| `services/api/osrs`    | `/api/v1/osrs`                                                 |
| `services/api/profile` | `/api/v1/{me,profile}`, `/@{user}`                             |
| `services/forum`       | `/forum`, `/api/v1/forum`                                      |
| `services/wallet`      | `/api/v1/{wallet,store,market,inventory,referral}`, `/referral` |

The forum and the wallet sit at the top of `services/` rather than here: each
is a product of its own with more than one consumer — rareicon is to read the
forum for in-game news, and the Discord flows spend from the wallet — so
neither is kbve.com's API any more than it is theirs.

Wallet, store, market and referral are one service because their writes settle
inside the same Postgres functions; the rest only read, and split cleanly.
Sessions are checked against Supabase Auth through `jedi::jwt_cache`, shared
with the token lookup and PostgREST client in `jedi`.

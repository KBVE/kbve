---
title: jobboard
description: Decoupled freelance job board — one Axum binary serves an embedded Astro site with React islands plus a REST /api.
domains:
    - host: jobs.kbve.com
      role: This site: static pages with React islands.
    - host: kbve.com/jobs/$N
      role: Astro SEO pages (future), same /api backend.
layout:
    - path: src/
      role: Axum service — REST + rust-embed site serve + Supabase-JWT auth.
    - path: astro/
      role: The site — Astro pages, React islands, design.md.
    - path: web/
      role: What the islands are built from; auth from @kbve/astro, workers and storage from @kbve/droid.
    - path: docker-compose.yml
      role: Local stack — kilobase Postgres → dbmate → seed → jobboard.
    - path: Dockerfile
      role: Multi-stage — node (astro build) → cargo (Rust) → runtime.
ports:
    - port: 5400
      role: Axum (site + /api) — the deployable.
    - port: 5401
      role: astro dev server (dev), proxies /api → :5400.
    - port: 54322
      role: Local Postgres (kilobase).
sources:
    auth: supabase.kbve.com (Supabase JWT)
    shared_npm: '@kbve/astro, @kbve/droid'
    db: kilobase Postgres
---

# jobboard

Decoupled freelance job board. Rust/Axum REST API on `:5400` that also serves
an embedded Astro site, React islands on the shared `@kbve/astro` auth and
`@kbve/droid` workers. One binary serves UI + `/api`. Layout, ports, and
domains live in the frontmatter above.

## Data Flow

```mermaid
flowchart LR
    User([Browser])
    Dev([astro dev :5401])

    User --> Axum[axum jobboard :5400<br/>site + /api]
    Dev -. proxies /api .-> Axum

    Axum --> Embed[rust-embed astro/dist<br/>or JOBBOARD_WEB_DIR]
    Axum --> API{/api/*, /health, /ready}
    API --> PG[(kilobase<br/>Postgres)]
    Axum -. verify JWT .-> Supa[(supabase.kbve.com)]

    Pages[Static pages + React islands] -. sign-in .-> Supa
    Embed --> Pages
```

## Layout

- `astro/` — the site. Every route is a static page; React mounts as islands
  where the page changes after load. Design rules in `astro/design.md`.
- `web/src/` — what the islands are built from: the api client, auth, the
  shared components and the session pages (login, post, apply, dashboard).
  Imported as `@web/*`.
- `server/` — the axum API, which embeds `astro/dist`.

## Commands

```bash
moon run jobboard:build          # astro build -> astro/dist
moon run jobboard:dev            # astro dev :5401, proxies /api -> :5400
moon run jobboard:check          # astro check
moon run jobboard:typecheck      # tsc over web/src
moon run jobboard:test           # vitest
moon run jobboard:server-dev     # the axum on :5400, serving astro/dist from disk
moon run jobboard:server-test
moon run jobboard:lint           # clippy on the axum
```

## Data

Every list and record is read from `/api` after the page loads; the build holds
no data. An island keeps the height of what it waits for, so rows, an empty
list and a failed read all land without moving the page.

Budgets are USD cents. The site shows dollars and what they contract for: a
cent is 10,000 credits (`formatCredits` in `web/src/lib/format.ts`,
`CREDITS_PER_CENT` in `server/src/wallet.rs`). kbve.com/market reads
`GET /api/gigs` from the browser, so that route stays open to other origins.

## Auth

Identity comes from a Supabase JWT (`sub` = `auth.users.id`, `kbve_username`
claim). The site signs in through `@kbve/astro`'s `AuthBridge` against the
same-origin `/supabase` proxy (OAuth leaves from `supabase.kbve.com` itself). The Axum service verifies the bearer token with
`SUPABASE_JWT_SECRET`.

> Local note: sign-in yields a real Supabase token, but the compose default
> `SUPABASE_JWT_SECRET` is a placeholder, so `/api/auth/me` rejects it locally
> unless you supply the real kbve secret. `/api/verticals` and browsing need no
> auth.

## Applications and contracts

A taker applies at `POST /api/gigs/<id>/applications`; the poster shortlists,
declines or accepts at `/api/gig-applications/<id>/*`. Accepting commits the
engagement and fills the gig, then proposes a contract to the wallet service
as the poster, on the engagement's id as idempotency key, and stores its id on
the engagement. Accepting again returns that contract, or finishes a proposal
the wallet never confirmed, on the terms first accepted. A refusal reopens the
gig when no earlier try can have made a contract: there was none, or the last
one is over a minute old and the wallet looked its key up. These answers of the
wallet say it did:

| Answer | Why |
| --- | --- |
| 400 `invalid_argument`, "invalid argument" | terms or arbiter refused |
| 404 `account_missing` | the poster, taker or arbiter has no wallet account |
| 422 `overflow`, `null_argument` | terms refused |

Any other answer after an earlier try leaves the gig filled: 401, 403 and a 400
that names a field come before the lookup, and a 404 without that code can be a
missing route. A 409 never reopens it, not even on the first try.

A contract cancelled in the wallet before it activates undoes the match: the
engagement goes, the application returns to the shortlist, and the gig reopens
if it is still filled. The server reads `wallet.contract` for this every 30
seconds, and when the poster lists a gig's applicants. A contract cancelled after
activation, or completed, changes nothing here yet.

`WALLET_URL` names the wallet service; it defaults to the in-cluster one.

`JOBBOARD_TEST_DATABASE_URL` points the route tests at a migrated kilobase
stack; without it they are skipped.

## How the site is served

- **Release / container** → `astro/dist` is baked into the binary with
  `rust-embed`; one static binary serves everything.
- **`JOBBOARD_WEB_DIR=<path>`** → Axum serves that directory from disk at
  runtime instead, so a rebuilt site shows without recompiling Rust.
  `server-dev` sets it to `astro/dist`.
- A path is answered by its file, then its page (`<path>/index.html`), then,
  for `/gigs/<id>` or `/talent/<handle>` not built, the section's `-` shell,
  which reads the id from the url. Anything else is `404.html` with a 404.
  `/api/*`, `/health`, `/ready` are real routes.

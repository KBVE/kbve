---
audited: 2026-12-14
status: done
issues: [318]
---

# jobboard — HTML first, React where the page moves

jobs.kbve.com serves a 521-byte `index.html` with an empty `#root`; nothing
paints until the 277 kB (gzip) entry chunk has run. The site moves to Astro:
every route is static HTML that paints on its own, React mounts only as
islands where something changes after load, and data stays in JS (TanStack
Query, droid's shared worker). Prefetch and CSS page transitions come from
Astro, as on kbve.com.

## Baseline (2026-12-14, live 1.0.x, headless Chrome)

| Profile | `/` FCP=LCP | `/gigs` | `/talent` |
| ------- | ----------- | ------- | --------- |
| desktop | 1.03 s | 1.01 s | 0.92 s |
| slow 4G + 4× CPU | 2.66 s | 2.52 s | 2.54 s |

Entry chunk 924 kB raw: react-dom 202, supabase-js ~210 (via
`@kbve/astro/auth/AuthBridge` in `lib/session.ts`), dexie 93, zod 88,
tanstack router 68, flatbuffers 21. jobboard sends no web vitals, so real
users are unmeasured.

**Target on slow 4G + 4× CPU:** FCP < 1.0 s on every route, LCP < 1.5 s on
the static routes, and no layout shift when an island mounts.

## Shape

- `apps/jobboard/astro` is the Astro project (`web/` is deleted at step 7), `output: 'static'`, with
  `@astrojs/react`, `prefetch: { prefetchAll: true }` and `ClientRouter`,
  the same as kbve.com.
- Layout, nav, footer and copy are `.astro`. Islands: the nav's account
  slot, list filters and results, forms (apply, post gig, profile), the
  dashboard, sign-in.
- An island's first render matches the HTML it replaces (skeleton of the
  same size), so mounting never shifts the page.
- Sign-in uses droid's `SupabaseGateway` and `@kbve/astro` auth, loaded by
  the islands that need it, not by the page.
- The axum server keeps the API and serves `dist/`. Its fallback changes
  from "any path → index.html" to per-prefix shells: `/gigs/<id>` →
  `gigs/_/index.html`, `/talent/<handle>` → `talent/_/index.html`, anything
  else → `404.html`. It fills `<title>` and the OG tags for those shells
  (`rest/seo.rs` already draws the OG images).

## Steps

Each lands alone and is measured against the table above.

0. **Measure real users.** jobboard reports web vitals through
   `@kbve/observ` like astro-kbve, so the move has a before and after.
1. **design.md + brand.json** at `apps/jobboard/astro`, from
   `lib/theme.ts` and `styles.css`, per AGENTS.md.
2. **Scaffold** Astro beside the SPA (`site-build`, `site-check`, `site-dev`).
   `merge-dist.sh` puts both builds in one `dist/` with the SPA shell as
   `spa.html`; the server serves an Astro page where one exists and
   `spa.html` for every other path, so each route switches over the moment
   it is ported. *Done.*
3. **Home** (`/`): hero, how-it-works, discipline grid as `.astro`; the
   account slot as an island. Proof page: measure, then decide go/stop.
   *Done.*
4. **Gigs, Talent** lists: one island each, filters in the query string
   (`useUrlSearch`, `replaceState`). *Done.*
5. **Gig and talent detail**: a `-` shell per section
   (`gigs/-/index.html`) that the server serves for any `/gigs/<id>`; the
   island reads the id from the url and `Seo` replaces the head tags Base
   marks `data-seo`. The server does not fill the head yet. *Done.*
6. **Login, apply, post, dashboard, account**: static shells with
   `client:only` islands; these need the session, so they load auth.
   `withApp` gives them the SPA root's providers; `SessionChrome` (cache
   watch, post-sign-in gate, dev banner) runs once per page. *Done.*
7. **Remove the SPA**: TanStack Router, `main.tsx`, the vite config. The
   server embeds `astro/dist`, and an unknown path is `404.html` with a
   404. `astro dev` on :5401 takes over the vite proxy. *Done.*
8. **Transitions and prefetch**: a card and its page share a
   `view-transition-name` (gig title; talent avatar and name), so the
   client router morphs one into the other; prefetch is `hover` for cards
   and `viewport` for the nav. The query cache now outlives navigation, so
   islands paint nothing of it until hydrated (`useHydrated`). *Done.*

## Results

| Route | Profile | SPA FCP / CLS | Astro FCP / CLS |
| ----- | ------- | ------------- | --------------- |
| `/` | desktop | 400 ms / 0.063 | 68 ms / 0 |
| `/` | slow 4G + 4× CPU | 2512 ms / 0.063 | 668 ms / 0 |
| `/gigs` | slow 4G + 4× CPU | 2352 ms / 0 | 704 ms / 0 |
| `/talent` | slow 4G + 4× CPU | 2292 ms / 0 | 716 ms / 0 |
| `/gigs/<id>`, built | slow 4G + 4× CPU | 2472 ms / 0 | 620 ms / 0 |
| `/gigs/<id>`, shell | slow 4G + 4× CPU | 2464 ms / 0 | 576 ms / 0.001 |
| `/talent/<h>`, built | slow 4G + 4× CPU | 2304 ms / 0.009 | 640 ms / 0 |
| `/talent/<h>`, shell | slow 4G + 4× CPU | 2312 ms / 0 | 580 ms / 0.016 |

Same local gzip server, median of 3. FCP = LCP except on the shells (the
record paints at about 1.6 s) and on talent profiles, where LCP is the
portfolio image from a remote host (about 2.1 s on both builds).

## On database rows

The build holds no gigs or talent (#355), so the lists wait for the API and keep
their height while they do. Local gzip server, a stub API with 300 ms latency,
median of 3 at 1280×720 on slow 4G + 4× CPU, no rows, as production is today:

| Route | FCP | CLS |
| ----- | --- | --- |
| `/` | 644 ms | 0 |
| `/gigs` | 596 ms | 0 |
| `/talent` | 596 ms | 0 |

CLS is also 0 unthrottled at 1280, 1920 and 390 px wide, scrolled to the end,
with rows and with none. The `built` rows above no longer exist: every record is
served the shell.

## Not changing

- The axum API, its routes and the database.
- jobs.kbve.com stays its own site; folding it into kbve-web is a later
  decision.

## Checks per step

- `moon run jobboard:test` and `moon run jobboard:server-test`.
- The baseline script (headless Chrome, both profiles) on a local build and,
  after release, on jobs.kbve.com.

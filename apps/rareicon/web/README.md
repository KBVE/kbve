# rareicon web

`rareicon.com`: an Astro/Starlight site whose bulk is an icon catalog, and the
axum that hands it out.

```
web/
  astro/     the site. 1254 icon terms under src/content/docs/icons/
  server/    rareicon-web. Static files, /health, nothing else
  e2e/       Playwright, against the real pair or against the container
  codegen/
    proto-to-zod.mjs   the schema the content collection validates against
    icons/             the pack scraper that writes the icon MDX
```

## Why the axum is in here

`apps/rareicon/server` is the game server. It scales on player count, it holds
where everybody is, and rolling it is a thing players feel. This one hands out
HTML. They share a name and a namespace and nothing else, so they are two
images with two versions, and the one that belongs to the website lives with
the website.

## The icons

Each MDX under `astro/src/content/docs/icons/` is one term -- one concept, such
as "sword" -- carrying every variant of it with the SVG inline in the
frontmatter. That is why a variant can be searched, recoloured and copied from
the page without a second request, and why all of "sword" lives on one URL.

The licence travels with the term, and the site renders it.

`codegen/icons/` is what writes those pages, out of Lucide, Tabler, Phosphor,
Simple Icons, Game Icons and a set of Iconify bundles. It is opt-in and its
output is committed -- pulling thousands of SVGs from the internet is not
something a build should do on its own -- and `dedup-keys.json` is the ledger
that keeps a re-run deterministic.

```sh
cd apps/rareicon/web/codegen/icons
pnpm install --ignore-workspace
pnpm gen:all
```

## The schema

`codegen/proto-to-zod.mjs` reads `schemas/proto/kbve/icon/v1/icon.proto` and
writes `astro/src/schemas/generated/icon.zod.ts`. The proto says what an icon
term is; nothing here restates it. `moon run rareicon-web:proto` regenerates,
and every task that builds or type-checks depends on it.

A field added to `IconTerm` and not to the collection schema is a field Astro
strips on the way in, silently, page by page. That is the failure the generator
exists to make impossible.

## Running it

A site built here has no game module, so `/play` renders its page and nothing more.
The image has both: its Dockerfile builds the game from `apps/rareicon/game` with the
published art.

```sh
moon run rareicon-web:dev           # astro dev
moon run rareicon-web:server-dev    # the pair: builds, then serves the build
moon run rareicon-web:e2e           # Playwright against that pair
```

`server-dev` is closer to what ships, and the suite drives it rather than
`astro dev` on purpose: the directory-to-index rewrite, the 404 status and the
Cache-Control on the JSON endpoints are all things only the server does, and a
suite pointed at the dev server reports them green whatever the container does.
Two of them were in fact wrong when this moved across.

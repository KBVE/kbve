# apps/memesh

meme.sh — Astro/Starlight front end. Builds static; `apps/memes-server` serves
the output and answers `/api/v1`.

Migrated from `apps/memes/astro-memes` in `github.com/KBVE/kbve`. `src/` and
`public/` are unchanged apart from the two files noted below.

## Changes from the source tree

**It has a package.json now.** It never did — every dependency was hoisted to the
KBVE root. Each one here is declared, with shared versions coming from the
workspace catalog.

**Cross-package paths became package resolution.** Three files reached into
sibling trees by relative path and now go through the export maps:

| file | was | is |
| --- | --- | --- |
| `src/lib/workers.ts` | `../../../../../packages/npm/droid/src/lib/workers/*` | `@kbve/droid/lib/workers/*` |
| `vitest.config.ts` | `resolve.alias` → `packages/npm/astro/src/index.ts` | pnpm workspace link |
| `tsconfig.json` | `paths` → `@kbve/astro`, `@kbve/droid` | pnpm workspace link |

`src/env.d.ts` is the exception. It still uses a relative `/// <reference path>`
to `packages/astro/src/starlight-virtual.d.ts`, corrected for the new layout:
that file declares the `virtual:starlight/*` modules rather than exporting
anything, so there is nothing an export map could point at.

**`proto` reads schemas/proto.** `codegen/proto-to-zod.mjs` pointed at
`packages/data/proto/meme/meme.proto`; it reads `schemas/proto/meme/meme.proto`
now. The output is byte-identical to the file KBVE has committed.

**`sync` is a task, and `check` depends on it.** `astro check` needs
`.astro/types.d.ts` for the Starlight virtual modules, and unlike `build` it does
not generate them itself.

**`outDir` is `./dist`.** It was `../../../dist/apps/astro-memes`, a repo-root
tree that the Axum project then copied out of.

## The e2e suite lives here

In the KBVE tree the Playwright suite is its own project, `apps/memes/memes-e2e`,
with its own `package.json`, `tsconfig.json` and `moon.yml`. Here it is `e2e/`
inside this project, and the two configs sit beside `astro.config.mjs`.

`apps/*` is globbed one segment deep, so a nested directory is not registered as
a project — the tasks belong to this one instead.

It keeps a typecheck of its own. `astro check --root web` only sees `web/`, so
`check-e2e` runs `tsc` over `e2e/` separately. The KBVE tree got this for free by
making the suite a project; folding it in would otherwise have dropped it
silently.

Neither task can pass until `apps/memesh-server` exists. `playwright.config.ts`
starts the server with `moon run memesh:server-dev`, and
`playwright.docker.config.ts` runs `kbve/memesh:<version>` read out of that
project's `Cargo.toml`.

The server edge is deliberately a string inside the config rather than a moon
`deps` entry. `memesh-server` wants to depend on this suite through its own e2e
task, and moon answers a cycle by refusing to build the graph at all. The KBVE
tree solved it the same way, for the same reason.

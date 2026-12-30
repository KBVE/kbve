# kbve

`kbve.com`. A grouping, not a moon project:

    web/          the Astro/Starlight site, moon id `kbve-web`
    web/server/   the axum that serves its build, published as `kbve-web`
    desktop/      the Tauri desktop app, moon id `kbve-desktop`

`kbve` is `crates/kbve`'s id, and that crate's name on crates.io, so this
directory does not take it. `.moon/workspace.yml` leaves `apps/kbve` out of the
`apps/*` glob and names each deployable under it in `sources`, the way
`services/api/gate` is named.

## What the site does not ship yet

Pages in the sections of `docs/` that `web/src/lib/external-docs.mjs` does not
load.

## Tasks

```bash
moon run kbve-web:build        # astro build -> web/dist
moon run kbve-web:check        # astro check
moon run kbve-web:dev          # astro dev
moon run kbve-web:server-dev   # build, then serve web/dist on 8080
```

## Releasing

Bump `version:` in `docs/project/kbve-web.mdx`. CI stamps `web/version.toml`
and the server's crate version from it and publishes
`registry.gitlab.com/kbve/workspace/kbve-web` at that tag. The footer reads
`version.toml`, so the site states the release it was built as.

## Routing

The gateway sends the dynamic routes -- `/api`, the forum, `@user` profiles --
to services of their own and everything else here; see
`docs/project/kbve-web.mdx`.

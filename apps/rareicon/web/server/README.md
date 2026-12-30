# rareicon-web

Serves the RareIcon website. `ServeDir` over the Astro build, `/health`, and
nothing else.

## What it does

- One `ServeDir` per asset prefix (`/_astro`, `/assets`, `/chunks`,
  `/pagefind`, `/images`), each with brotli and gzip variants precompressed at
  image build time.
- A root fallback that appends `index.html` on directories, because every page
  of the site but the root is a directory on disk.
- Astro's own `404.html`, served at a 404 status. A 200 there has search
  engines index every typo'd URL on the site.
- `Cache-Control` by path: immutable for the content-hashed bundles, five
  minutes for `/api/`, revalidation for pages.
- CORP on assets and COEP on the bundles, so a cross-origin-isolated subsite on
  this origin can embed them. The isolation headers for such a subsite are its
  own to set.

## Env

| Variable                | Default | Meaning                              |
| ----------------------- | ------- | ------------------------------------ |
| `HTTP_HOST`             | 0.0.0.0 |                                      |
| `HTTP_PORT`             | 4323    |                                      |
| `STATIC_DIR`            | `dist`  | the Astro build to serve             |
| `STATIC_PRECOMPRESSED`  | on      | look for `.br` / `.gz` beside a file |

A missing `STATIC_DIR` fails at boot rather than 404ing every request for the
rest of the process's life: an image whose `dist/` did not make it in is broken
in a way no request will ever fix.

## What it does not link

The KBVE tree's `axum-rareicon` got this router from the shared `kbve` crate,
and paid for it in diesel, reqwest, argon2 and jsonwebtoken -- a database driver
and a password hasher in a process that hands out HTML, and a six-stage
Dockerfile with a cargo-chef recipe to make that bearable. The router is two
hundred lines; they are in `src/static_site.rs`, and the dependency list is
axum, tower-http and tokio.

There is no API here. The dynamic half of RareIcon is `rareicon-server`.

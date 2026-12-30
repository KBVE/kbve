# herbmail

`herbmail.com` — an Astro/Starlight site that signs in against Supabase and
reads a mailbox.

    web/      the site, built static to web/dist
    server/   the axum that serves it, and nothing else

One image, one version, one port, published as `herbmail-web`.

## The API is not here

The mailbox it reads is `services/mail`: one API for every surface that sends
mail, rather than one per site. The KBVE tree shipped `herbmail-api`, an axum
that served this site *and* answered `/mail/*`; that arrangement made the site
and the mail API one release, and gave rareicon no way to use the same mailbox
without a second instance of it.

The split is at the gateway, not in the client. `kube/herbmail`'s HTTPRoute
sends `/mail` to `mail-service` in the `mail` namespace and everything else to
this image, so `web/src/lib/api.ts` keeps fetching relative paths, the bearer
never crosses an origin, and there is no CORS allowlist to keep in step.

## Tasks

```bash
moon run herbmail:build        # astro build --root web -> web/dist
moon run herbmail:check        # astro check
moon run herbmail:server-dev   # build, then serve web/dist on 8080
moon check herbmail            # everything above, plus the server's tests
```

## Releasing

Bump the version in `docs/project/herbmail.mdx`; `tools/version-sync`
stamps `version.toml` and `server/Cargo.toml`, CI publishes that tag, and the
deploy job repoints `kube/herbmail/manifests/herbmail-web-deployment.yaml`. The
footer reads `version.toml` and the binary reports its own crate version on its
first line of log, so the number a visitor sees and the number the process
states are both the tag that shipped.

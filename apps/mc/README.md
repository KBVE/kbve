# mc

The KBVE Minecraft network. A grouping, not a moon project:

    server/     the Fabric survival server on Agones, moon id `mc`
    lobby/      the PaperMC lobby and fallback, moon id `mc-lobby`
    velocity/   the Velocity proxy and its Kotlin plugins, moon id `mc-velocity`
    branding/   the icon and banner sources, and the Modrinth listing art

The kbve.com Minecraft API lives with the other APIs, in `services/api/mc`
(`kbve-mc`).

`.moon/workspace.yml` leaves `apps/mc` out of the `apps/*` glob and names each
project under it in `sources`.

## Tasks

```bash
moon run mc:test           # the server's checks
moon run mc:image          # the server image, likewise mc-lobby:image, mc-velocity:image
moon run kbve-mc:dev       # the API
```

## Releasing

All four share one page, `docs/project/mc.mdx`: `mc` at its top level, and
`mc-lobby`, `mc-velocity` and `kbve-mc` under `parts:`. Release any of them by
app name and version-sync edits the right line:

```bash
moon run version-sync:sync -- bump mc-velocity 1.5.3
```

Each folder's `version.toml` names its image, and `main` publishes a new version
once as `ghcr.io/kbve/kbve/<app>:<version>`.

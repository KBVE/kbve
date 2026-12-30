# arpg

The arpg behind `arpg.kbve.com`. A grouping, not a moon project:

    server/       the simgrid game server, moon id `arpg-server`
    web/          the Phaser client, moon id `arpg-web`
    web/server/   the axum that serves its build, published as `arpg-web`
    e2e/          Playwright suites for both, moon id `arpg-e2e`

The client's art is in LFS on `git.kbve.com`. `./kbve.sh -lfs arpg pull` fetches it;
CI does the same before it builds the image, because `web/version.toml` says `lfs`.

## Tasks

```bash
moon run arpg-server:dev      # the game server on 7979
moon run arpg-web:dev         # vite, against PUBLIC_ARPG_GAME_WS
moon run arpg-e2e:component   # Playwright component tests
```

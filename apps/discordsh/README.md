# apps/discordsh

```
web/          Astro/Starlight site, builds static to web/dist
web/server/   discordsh-web, the axum that serves that dist
web/e2e/      Playwright, drives the pair
bot/          discordsh-bot, the Discord gateway bot, its own moon project
```

The API is not here: the gateway sends `/api/v1/ballot/*` to
[kbve-ballot](../../services/ballot) and everything else to `discordsh-web`.

```bash
moon run discordsh:build            # astro build --root web
moon run discordsh:check            # astro check
moon run discordsh:test             # the server's tests
moon run discordsh:e2e              # Playwright against web/
moon run discordsh:server-dev       # the axum serving web/dist on 4321
```

The image builds from `Dockerfile`, at the version in `version.toml`.

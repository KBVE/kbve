# discordsh-bot

Standalone Discord gateway bot for DiscordSH.

## Features

- Poise/serenity Discord gateway with shard support
- Slash commands: `/github`, `/gh`, `/gl`, `/dungeon`, `/skills`, `/palworld`, `/windmill`, `/ping`, `/status`, `/health`, `/admin`
- Embed Dungeon game with bevy_battle combat and bevy_inventory item management
- GitHub issue/PR management with SVG card rendering
- `/gl`: GitLab issues, boards, merge requests and project card for the project routed to the server, on the same cards; confidential issues never show. `/gl dispatch` in an issue's thread labels it `dispatch::claude` for the desktop master to start a worker on. `/gl agents` lists the desktop's running workers from the note the app keeps on a tracking issue, or says the desktop is offline when that note is over 25 minutes old or unreadable; a worker on a confidential issue, or on an MR that names one, is a row without numbers
- Player persistence via Supabase
- Minimal health HTTP server on port 4322 for k8s probes

## Architecture

```
discordsh-bot
├── discord/           # Bot framework, commands, components
│   ├── commands/      # Slash command handlers
│   ├── components/    # Interactive button/select handlers
│   ├── embeds/        # Notice board, task board, status
│   └── game/          # Embed Dungeon (types, logic, combat, cards, persistence)
├── health/            # Background CPU/memory monitoring
├── health_server.rs   # Minimal axum health endpoint
├── tracker/           # Shard tracking (Supabase-backed)
├── state.rs           # Central AppState
└── main.rs            # Entry point + bot restart loop
```

## Environment Variables

| Variable                    | Required | Description                                                  |
| --------------------------- | -------- | ------------------------------------------------------------ |
| `DISCORD_TOKEN`             | Yes      | Discord bot token                                            |
| `SUPABASE_URL`              | No       | Supabase API URL (for persistence)                           |
| `SUPABASE_SERVICE_ROLE_KEY` | No       | Supabase service role key                                    |
| `GITHUB_TOKEN`              | No       | GitHub PAT for API commands                                  |
| `GITHUB_DEFAULT_REPO`       | No       | Default repo for `/github` commands (default: `KBVE/kbve`)   |
| `GITLAB_ISSUE_ROUTES`       | No       | `owner/repo=guild:forum[,...]`: forum sync and `/gl` project |
| `GITLAB_TOKEN`              | No       | GitLab project token for `/gl` and thread replies as notes   |
| `GITLAB_DISPATCH_USERS`     | No       | Discord user ids allowed `/gl dispatch` (unset: nobody)      |
| `HEALTH_PORT`               | No       | Health server port (default: `4322`)                         |
| `FONT_PATH`                 | No       | Path to game font (default: `alagard.ttf`)                   |
| `SYMBOL_FONT_PATH`          | No       | Path to symbol font (default: `NotoSansSymbols-Regular.ttf`) |
| `SHARD_ID`                  | No       | Shard ID for distributed sharding                            |
| `SHARD_COUNT`               | No       | Total shard count                                            |
| `GUILD_ID`                  | No       | Dev guild for command registration                           |

## Build

```bash
cargo build --release -p discordsh-bot
```

## Docker

```bash
docker build -f apps/discordsh/bot/Dockerfile -t kbve/discordsh-bot .
```

## Related

- [`DISCORDSH_GAMEIDEA.md`](./DISCORDSH_GAMEIDEA.md) — Embed Dungeon design, architecture and roadmap
- [`../SQL_DUNGEON.md`](../SQL_DUNGEON.md) — proposed cross-door (bot + BBS) schema
- [`../api/`](../api/) — HTTP server (Astro site, REST API)
- [`./e2e/`](./e2e/) — E2E smoke tests
- `packages/rust/bevy/` — game engine crates (dungeon, items, inventory, battle, NPC, quests)

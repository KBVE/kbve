# `schemas/sql/schema` — Per-Schema DDL Mirror

Hand-authored reference DDL grouped by Postgres schema. This tree is the **review surface** for SQL changes — it does not run against the database directly. Reviewed changes get promoted into a dated [`../dbmate/migrations/`](../dbmate/migrations/) file, which is what dbmate actually applies.

## Schemas

| Directory                    | Postgres schema | Owner / consumers                                                                                  |
| ---------------------------- | --------------- | -------------------------------------------------------------------------------------------------- |
| [`apikeys/`](./apikeys/)     | `apikeys`       | KBVE account API keys: hashed keys, `apikeys.caller(scope)` for key-aware RPCs, session-only management. |
| [`discordsh/`](./discordsh/) | `discordsh`     | Discord game-data service (servers, votes, dungeon profiles, guild vault).                         |
| [`events/`](./events/)       | `events`        | Signed webhooks: outbox, per-user endpoints, deliveries; mail's events by trigger; delivered by services/workflows. |
| [`firewall/`](./firewall/)   | `firewall`      | Bans, word rules, limit overrides and their audit log; `services/firewall` publishes them as a snapshot. |
| [`forum/`](./forum/)         | `forum`         | KBVE forum core (spaces, threads, engagement, moderation, RPCs).                                   |
| [`gh/`](./gh/)               | `gh`            | L2 cache for GitHub issue/PR metadata + lease-based event queue feeding the discordsh thread sync. |
| [`inventory/`](./inventory/) | `inventory`     | KBVE-owned ledger of items (canonical bank-style), bridge coordinator + receipt, 2FA gate.         |
| [`mail/`](./mail/)         | `mail`          | herbmail.com mailbox store: inbound rows from the Stalwart MTA hook, reply-only outbound rows from herbmail-api, recipient lookup for Stalwart. |
| [`machine/`](./machine/)   | `machine`       | Machines reached through dashboard-proxy and desktop-proxy (Vibeshine hosts, KubeVirt VMs, Kasm workspaces) and who may use them. |
| [`mc/`](./mc/)               | `mc`            | Minecraft server (auth, characters, containers, players, skills, transfers).                       |
| [`meme/`](./meme/)           | `meme`          | Meme social platform (cards, engagement, moderation, social, RPCs).                                |
| [`osrs/`](./osrs/)           | `osrs`          | OSRS data tables and read RPCs.                                                                    |
| [`ows/`](./ows/)             | `ows`           | Open World Server (characters, abilities, inventories, chat, areas of interest, …).                |
| [`pgsodium/`](./pgsodium/)   | `pgsodium`      | Who may call the extension's functions; the schema itself is the extension's.                      |
| [`profile/`](./profile/)     | `profile`       | Cross-app user profiles.                                                                           |
| [`public/`](./public/)       | `public`        | Shared helpers other schemas build on (`gen_ulid()`, the PostgREST reload event triggers). Not a full mirror of `public`.               |
| [`realtime/`](./realtime/)   | `realtime`      | What is left of Supabase Realtime, which is retired: one policy and one trigger function.           |
| [`referral/`](./referral/)   | `referral`      | Per-user referral links, click log, reward policy. Credits to wallet via `'referral'` source_kind. |
| [`roles/`](./roles/)         | —               | Cluster roles the migrations create (no passwords). Roles are cluster-wide, so no schema owns them. |
| [`staff/`](./staff/)         | `staff`         | Bitwise staff permission / access-control tables.                                                  |
| [`tracker/`](./tracker/)     | `tracker`       | Activity / metrics tracking.                                                                       |
| [`vault/`](./vault/)         | `vault`         | Encrypted secret storage helpers.                                                                  |
| [`wallet/`](./wallet/)       | `wallet`        | Multi-currency ledger + coupons + khash marketplace (listings, bids, treasury fee).                |
| [`workflows/`](./workflows/) | `workflows` | Runs and step results of services/workflows; definitions live in docs/workflowdb. |

## File layout convention

Each schema directory follows the same pattern:

```
schema/<schema>/
  <schema>_core.sql          ← tables, types, base indexes
  <schema>_<feature>.sql     ← feature-grouped extensions (e.g. meme_engagement.sql)
  <schema>_rpcs.sql          ← service RPC functions exposed to PostgREST
```

- File prefix matches the schema name so `\i schema/<schema>/*.sql` glob-loads in alphabetical order.
- Tables → indexes → views → triggers → policies → functions → grants. Within a single file, in that order.
- RPCs that read are `service_get_*`; RPCs that mutate are `service_<verb>_*`. Keep them in `<schema>_rpcs.sql`.
- Cross-schema FKs are allowed but should be declared in the **referencing** schema's file, not the referenced one.

## Promoting a change to a migration

1. Edit the relevant file under `schema/<schema>/`.
2. In `schemas/sql/dbmate`, run `dbmate new <description>` and copy the change into it, with its `down` part.
3. Write `migration-tests/<name>.test.sql` and run `moon run sql:test-changed`.

The `schema/` tree is intentionally **idempotent-safe**: every CREATE uses `IF NOT EXISTS`, every function uses `CREATE OR REPLACE`. That makes a clean bootstrap (`\i schema/<schema>/*.sql`) work on an empty database for local testing. dbmate migrations don't share that constraint — they assume a known prior state.

## Related

- dbmate-managed migrations + applied changelog: [`../dbmate/`](../dbmate/).
- Local dev compose stacks: [`../dbmate/dev-docker-compose.yml`](../dbmate/dev-docker-compose.yml).
- Pre-dbmate / archaeology: [`../old/`](../old/) — kept for reference, do not apply.

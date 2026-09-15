# `discordsh` migration notes

Captured 2026-09-15 from `kbve/kbve` @ `packages/data/proto/kbve/discordsh.proto`
(395 lines).

**Status: landed as `kbve/discordsh/v1/`, with five messages rehomed to
`kbve/git/v1/`. The Zod half moved with it.**

---

## 1. One package, three domains

`discordsh.proto` held a Discord server directory, a dungeon crawler's save
data, and a GitHub integration's webhook and queue plumbing, in one package
behind one service. They share a Discord bot and nothing else.

| what | where it went |
|---|---|
| directory: listings, votes, tags, browse | `kbve/discordsh/v1/discordsh.proto` |
| dungeon: profiles, runs, leaderboards | `kbve/discordsh/v1/discordsh_dungeon.proto` |
| per-guild bot config | `kbve/discordsh/v1/discordsh_agent.proto` |
| GitHub hooks, deliveries, PAT checks | `kbve/git/v1/git_github.proto` |
| the `gh.issue_event` queue | `kbve/git/v1/git_event_queue.proto` |

`GithubRepoHook`, `WebhookDelivery` and `PatValidation` describe the GitHub
API. `EventQueueStats`, `FailedEvent` and `PendingEvent` describe
`gh.issue_event`, a table in the `gh` schema. A Discord bot drains that queue;
it does not own it, and the Forgejo half of `kbve.git.v1` already had
`ForgejoHook` with no GitHub counterpart.

The frozen file also imported `kbve/agents.proto` and used nothing from it.

## 2. The same six messages generated twice, and drifted

The codegen registry had two entries over the one package -- `discordsh` and
`discordsh_agents` -- and their `include` lists **overlapped on six messages**.
`DiscordshConfig`, `GithubRepoHook`, `WebhookDelivery`, `EventQueueStats`,
`FailedEvent` and `PendingEvent` were emitted into both
`packages/data/codegen/generated/discordsh-schema.ts` and the copy vendored
into `@kbve/droid`.

The two copies disagreed on nine fields:

| field | `discordsh-schema.ts` | vendored into droid |
|---|---|---|
| `PendingEvent.actor` | `.optional()` | `.nullish()` |
| `PendingEvent.claimed_at` | `.optional()` | `.nullish()` |
| `FailedEvent.actor` | `.optional()` | `.nullish()` |
| `FailedEvent.last_error` | `.optional()` | `.nullish()` |
| `EventQueueStats.last_delivered_at` | `.optional()` | `.nullish()` |
| `EventQueueStats.last_recorded_at` | `.optional()` | `.nullish()` |
| `EventQueueStats.oldest_pending_at` | `.optional()` | `.nullish()` |
| `WebhookDelivery.action` | `.optional()` | `.nullish()` |
| `GithubRepoHook.url` | `.optional()` | `.nullish()` |

The source of these rows is Postgres, which returns `null`, not `undefined`.
The `@kbve/proto` copy would have rejected every row the droid copy accepts.
It never did, because nothing imported it: only `SubmitServerRequestSchema` is
read out of `discordsh-schema.ts`, and the six were dead weight that happened
to be wrong.

`barrel-check` did not catch the collision because the vendored file is not in
the barrel. The two entries emit disjoint sets now.

## 3. The edge function mirrored the submit schema by hand

`services/functions/deno/functions/discordsh/validate.ts` opened with:

> Mirrors the proto-generated SubmitServerRequestSchema ... Kept in sync
> manually

So the browser validated a submission against the generated schema and the
edge function validated the same submission against a hand-maintained copy,
on the surface that decides what enters a public directory. They were in fact
identical when this was written, which is the good case and not a durable one.

The registry already supported `denoZod` vendoring -- the `agents` entry uses
it for `_shared/agents-schema.ts`. `discordsh` simply never adopted it. The
generated schema is vendored to `submit-schema.ts`, `server.ts` imports it,
and `validate.ts` is deleted.

## 4. The dungeon schema was behind the table

`discordsh.dungeon_profiles` carries six columns the proto had no field for,
and the bot carries its own Rust struct rather than a generated one -- which
is how they were added without the proto noticing.

| column | in frozen proto |
|---|---|
| `skills` JSONB | no |
| `faction_standing` JSONB | no |
| `auth_user_id` UUID | no |
| `active_mode` TEXT | no |
| `active_mode_session_id` TEXT | no |
| `active_mode_started_at` TIMESTAMPTZ | no |

`skills` is a serialized `bevy_skills::SkillProfile` shared with the isometric
game. It is `google.protobuf.Struct` rather than a message: the column is JSONB
precisely because that shape still moves, and a message would claim a
precision the isometric side has not settled.

`faction_standing` is `{"crystal-order": 25, "shadow-court": -10}`, which is a
`map<string, int32>` exactly. Standing is signed -- a faction can dislike you.

The three `active_mode*` columns are one thing: a lease that stops a player
having the Discord dungeon and the isometric game open at once, with stale
claims overridable after thirty minutes. They are a `ModeLock` message, and
the `PlayMode` enum replaces a TEXT column whose two values lived in a CHECK.
`ClaimMode` and `ReleaseMode` are RPCs now; the frozen service had neither,
which meant the lock existed in SQL and in no schema.

Two smaller fixes:

- The proto called the class field `class`. The column, the Rust struct and
  the SQL comment all call it `class_id`; the proto was the only dissenter, so
  the name follows the other three.
- `DungeonRun` became `Run` and `DungeonProfile` became `Profile`. The package
  says `discordsh.v1` and the file says dungeon.

`DungeonInventorySlot` keeps `item_id` and `qty` rather than becoming
`kbve.common.v1.ItemAmount`. They are the same idea, but these field names are
keys inside a JSONB column whose shape `discordsh.is_valid_inventory` enforces,
so adopting `item_ref`/`quantity` is a migration of a live column for a rename.

## 5. Two more value sets that lived only in SQL

`gh.issue_event.delivery_state` is a `SMALLINT` with `CHECK IN (0, 1, 2, 3)`
and a column comment spelling out pending, claimed, delivered, dead_letter.
The proto carried it as a bare `int32` and the generated Zod as `z.number()`.
It is `EventDeliveryState` now, numbered as the column numbers it -- zero is
PENDING, which is also the column's `DEFAULT`. `buf.yaml` carries the
`ENUM_ZERO_VALUE_SUFFIX` ignore with that reason.

`discordsh.servers.status` and `.categories` were already enums in the proto,
and the SQL cites them by name in its own column comments. They gained
`const_array` and numeric-code exports so the browser can render a status
without a hand-written lookup.

## 6. TypeScript names were held deliberately

`schemaNames` and `typeNames` keep droid's existing spellings --
`GithubRepoHookSchema`, `WebhookDelivery`, `FailedEvent`, `DiscordshConfig` --
over the renamed messages. Renaming droid's public surface touches ten files
and `index.ts`, which other packages import; it is a real cleanup and it is not
this PR. All fourteen names droid imports still resolve.

## 7. Recorded, not done

1. **`droid` hand-writes its own `PatValidation`** in
   `src/lib/agents/types.ts` rather than using the generated one, so that
   shape now exists three times. The generated `PatValidationSchema` is
   exported and unused, waiting for the rename PR.
2. **The dungeon service is not the transport.** The bot reaches persistence
   over JSON REST -- `resp.json::<Vec<DungeonProfile>>()` -- against the
   `public.proxy_*` RPCs, not over the gRPC service this file declares. The
   service describes an interface nothing speaks, the way
   `kbve.mc.v1.mc_lot` describes a wire it does not produce.
3. **`apps/discordsh/bot` still carries hand-written structs** for `Profile`,
   `RunSummary` and `LeaderboardEntry`. They are what drifted; pointing the
   bot at the generated Rust is the change that stops it happening again.

---
audited: 2026-11-27
status: proposed
issues: [274]
---

# Firewall: one place for bans, limits and word filters

Tracked in [#274](https://gitlab.com/kbve/workspace/-/work_items/274).

Bans, rate limits and content filters are written once per service today. The
same idea lives in up to seven copies, each with its own keys, thresholds,
storage and failure mode, and a ban in one corner of KBVE means nothing in the
next. This plan puts the rules in one place, the checks in one crate, and the
distribution, health and alerting in one path.

## What exists (inventory 2026-11-27)

**Identity bans: six systems, no common user ban.**

- Forum: `forum.forum_user_profiles.is_banned` + `ban_expires_at`
  (`schemas/sql/schema/forum/forum_user.sql:61`), checked by RLS and ~10 RPCs.
  Set only by `service_record_moderation`, which no app calls.
- Minecraft: `mc` status flags `SUSPENDED`/`BANNED` (`mc/mc_auth.sql:19`), which
  nothing reads on join; vanilla `banned-players.json` per backend, fed by the
  Discord relay.
- IRC: ergo oper bans in `ircd.db`.
- rareicon: in-memory `Roster.bar` per lobby, a ConfigMap denylist
  (`RAREICON_LOBBY_DENY`), Steam `publisherbanned`.
- discord.sh listing status 4, meme status 7 (content, not people).
- `profile.blocks` (user-to-user blocks; personal, stays where it is).

**Rate limits: seven hand-written fixed-window limiters, three Valkey ones.**

- Valkey-backed: bbs `Limiter` (`services/bbs/src/bbs/limit.rs:33`), chat
  `ratelimit::verdict` (`services/chat/src/gateway/ratelimit.rs:94`, key is the
  bare nick), jedi `KeyLimits` (`crates/jedi/src/auth/key_limits.rs:88`, mail only).
- In-memory per replica: mail `RateLimiter`, ballot `IpLimit`, metrics
  `Sharded`, rows `LoginThrottle`, kbve crate `rate_limit_middleware` (unused),
  discordsh `CommandRateLimiter`, Deno `_shared/ratelimit.ts`.
- In Postgres: discord.sh votes/bumps/reports, mail daily cap, friend requests,
  MC code lockout, referral credit, guild tokens. These are business quotas and
  stay in SQL.
- Config: ergo `connection-limits`, velocity `login-ratelimit`.

**Content filters.**

- Chat gateway: links, word list from Valkey `chat:filter:words`, repeat flood
  (`services/chat/src/gateway/filter.rs`). The list is mirrored by the discordsh
  bot from `profile.username_banlist` rows tagged profanity/slur; the rows are
  regexes, the gateway matches them as plain lowercase substrings.
- `is_safe_text` twice (meme, discordsh), the markdown sanitiser, the relay
  `sanitize`.

**Network.** No rate limit or IP deny at Envoy Gateway; no WAF config in the
repo. Client IP is derived three different ways; Deno and the kbve crate trust
the client-written leftmost `X-Forwarded-For` (#207).

**Gaps the duplication causes.**

- bbs chat writes to ergo with no word or link filter; only the web path filters.
- The discordsh Discord-to-IRC relay has no rate limit or word filter.
- A forum ban is not checked by chat, bbs, mail or the MC relay.
- Forum posting (#192), wallet referral clicks (#202), rareicon `/token` (#245)
  and several Deno functions have no limit at all.
- Per-replica limiters multiply their limit by the replica count.
- A Valkey outage fails some limiters open (#151) and left the gateway
  filterless (#263).

## Shape

```mermaid
flowchart LR
    SQL["Postgres: firewall schema"] --> PUB["firewall service: publisher + staff API"]
    PUB --> VK["Valkey: fw snapshot + fw:changed"]
    VK --> CRATE["crates/shieldwall in each Rust service"]
    PUB --> HTTP["/v1/check for Deno and non-Rust callers"]
    CRATE --> SVC["chat, bbs, forum, mail, rareicon, rows, wallet ..."]
    SQL --> RLS["firewall.is_banned in RLS"]
```

### 1. Rules: one schema

`firewall` schema, written through dbmate:

- `firewall.bans`: `subject_kind` (user, ip, steam, discord, mc), `subject`,
  `scope` (`global` or a surface: chat, forum, bbs, rareicon, mc, mail ...),
  `reason`, `expires_at`, `created_by`, `revoked_at`. A global ban covers every
  scope. An address ban is global only, so an appeal has one list to look in.
- `firewall.words`: `pattern`, `match` (word, substring, regex), `category`
  (profanity, slur, link, reserved), `scopes` (chat, username, forum ...),
  `active`. The profanity and slur rows move here from `username_banlist`; the
  reserved-name rows stay there.
- `firewall.limits`: `scope`, `key_kind` (user, ip, nick, apikey), `max`,
  `window_secs`, `action` (throttle, refuse, kick). Services keep compiled
  defaults; a row overrides one without a redeploy.
- `firewall.actions`: append-only log of who banned, unbanned or changed a rule.
- `firewall.is_banned(kind, subject, scope)`: stable SQL function for RLS, so
  forum policies call it in place of their own flag (the forum columns become a
  view over `firewall.bans` during the move).
- Writes only through staff-gated RPCs; reads by `service_role` and the
  publisher's own role (the per-service-db-roles pattern).

The shapes go in `schemas/proto/kbve/platform/v1/firewall.proto` first (`Ban`,
`WordRule`, `LimitRule`, `Snapshot`, `Verdict`), beside `backup.proto` and
`gameops.proto`: like them it serves every product, not one.

### 2. Checks: `crates/shieldwall`

One crate every Rust service links:

- `Firewall::from_env()` holds the last good snapshot, refreshed on the
  `fw:changed` pub/sub message and every 60 s, with the fast first-load retry
  the gateway has now.
- `banned(subject, scope) -> Option<Ban>`.
- `check(scope, key) -> Verdict { Allow, Throttle(retry_after), Refuse, Kick }`,
  built on `KvCache::check_rate` with keys `fw:rl:<scope>:<key>`. Without L2 it
  falls back to an in-process window per scope. It never fails open (#151).
- `filter(scope, text) -> Decision`: links, words, repeat flood. Text and
  patterns are both normalised first: NFKC, lookalike letters folded to Latin
  inside a word that holds a Latin letter (a short vendored table, not the UTS
  39 skeleton, which rewrites Latin letters and breaks the link regexes),
  separators and zero-width removed, common digit/symbol swaps folded. Matching
  is on word boundaries with an allowlist, so the Scunthorpe cases are tested,
  not guessed. `is_safe_text` moves here too.
- `client_ip(headers, trusted_hops)`: one derivation, cf-connecting-ip then
  XFF counted from the right (#207).
- Health and metrics helpers: `fw_snapshot_loaded`, `fw_snapshot_age_seconds`,
  `fw_words`, `fw_verdicts_total{scope,verdict}`, plus the `/ready` gate. One
  PrometheusRule covers every service.

### 3. Distribution: `services/firewall`

A small service, the only writer of the Valkey snapshot:

- Reads the schema with its own role, writes `fw:snapshot` (versioned) and
  publishes `fw:changed`. It replaces the discordsh bot's blocklist mirror, so
  the chat filter stops depending on the Discord bot.
- Staff API for ban, unban and rule edits, with the audit log; the Security
  page's Bans section sits on it (step 9).
- `/v1/check` and `/v1/filter` for callers without the crate (Deno functions,
  the Kotlin MC plugin), using the same client-IP rule.

### 4. Edges that keep their own enforcement

Some systems enforce natively and get the rules pushed to them instead:

- ergo: the publisher sets global bans as ergo account suspensions over the
  oper interface.
- Minecraft: velocity checks `/v1/check` on login, which also gives the MC
  status flags a reader.
- rareicon: the server consults `banned(steam, rareicon)` on join (#93); the
  lobby ConfigMap goes away.
- Envoy Gateway: a per-IP global limit on the public listeners as the coarse
  outer layer, with the same trusted-hop count.

## Steps

Each step ships alone and leaves things working.

1. Proto and plan review (this doc).
2. dbmate migration for the `firewall` schema; seed `firewall.words` from the
   profanity/slur banlist rows. Shown before it is run.
3. `crates/shieldwall` with the filter (normalisation and its tests) and the
   limiter; the chat gateway moves onto it. Closes the dodged-spelling item.
4. `services/firewall` publisher; discordsh mirror removed; the gateway reads
   `fw:snapshot`. Closes the "gateway reads the banlist itself" item. The staff
   API takes the actor from the verified session, never the request body. It
   refuses to publish a regex row outside the syntax Rust and JS share. Before
   it runs, the seeded regex rows are read by hand: they were written for
   usernames, and some (`a$$`, `f*ck`) match ordinary chat text.
   - 4a: `services/firewall` reads the schema as `firewall_publisher`, polls
     `firewall.state.version` every 5 s, and writes `fw:snapshot` (protobuf,
     base64) when it moves and every 60 s. A snapshot `shieldwall::Rules`
     cannot build is not written. The gateway prefers `fw:snapshot` and polls
     it every 15 s; the legacy list stays its fallback until a pod has seen
     one. `fw:changed` pub/sub waits until a reader needs faster than polling.
     20261205212406 takes the seeded username regexes off chat (they keep
     profile), as the gateway's legacy path always did; staff rows are untouched.
     A limit with no steps is left out, so the service default holds.
   - 4b: the CNPG login, manifests and first release. Its `KBVE_KV_URL` names
     Valkey database 0 and leaves the namespace at `kbve:cache`: the chat gateway
     reads `fw:snapshot` there, and bbs is pointed there by `BBS_FIREWALL_KV_URL`.
   - 4c: the staff API. 4d: the discordsh mirror removed.
5. bbs chat and the discordsh relay get the filter and the limiter (gaps above).
   The relay checks a Discord line on the chat surface, keyed by the Discord
   id, and also refuses it under a discord.sh ban or mute; a refused line gets
   a 🚫 reaction. A ban on the linked KBVE account reaches it with step 7.
6. Limits adopted where missing or per-replica: forum (#192, #191), wallet
   (#202), rareicon `/token` (#245), API keys (#167), then mail, ballot,
   metrics, rows. The seven hand-written limiters are deleted as each moves.
   Follow-ups from the 3b review: a migration pins `canonical_subject`'s
   `lower()` and `[:space:]` to ICU and checks a nick's length after lowering,
   with a vector file both readers pass.
7. Bans: the forum flag becomes a view over `firewall.bans`; chat, bbs, mail and
   the relays check global bans. RLS needs a definer wrapper over `is_banned`
   granted to `authenticated` by name.
8. Edge adapters: ergo, velocity, rareicon (#93), Envoy (#207), Deno helper.
9. A Bans section on the dashboard Security page (`docs/dashboard/security.mdx`)
   behind `StaffGate`: every ban and action for a subject, fetched with the
   viewer's session from the staff API, never baked into the page's feed. The
   gate only hides the section; the staff API and the SQL definers check the
   staff bits again (read: USER_VIEW or a moderator bit; write: MODERATOR or
   CONTENT_MODERATE).

## Not in scope

- Business quotas in SQL (votes, bumps, mail daily caps, friend requests).
- `profile.blocks`: a user's own block list.
- Content status on listings and memes: moderation of things, not people.

## Decided

- Address bans stay, in one global list (2026-11-28): a range costs a row, and
  an appeal has one place to look.
- The crate is `shieldwall`; `firewall` is taken on crates.io.

- Ban effects are a ladder (2026-11-30): BAN takes in MUTE, MUTE takes in
  HIDE; the subject is told the strongest.

## Open questions

- Does a global ban also block sign-in (GoTrue), or only every surface after it?
- Should Deno functions call `/v1/check`, or move behind a Rust service first?

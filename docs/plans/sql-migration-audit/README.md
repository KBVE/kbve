---
audited: 2026-11-26
status: partial
issues: [136]
---

# sql-migration-audit — all 137 migrations, 2026-11-18

Tracked in [#136](https://gitlab.com/kbve/workspace/-/work_items/136).

Read-only review of `schemas/sql/dbmate/migrations/`, judged on the final
state each schema ends in, then the worst findings checked against the live
`supabase` database (read-only). Status: **fixed** (migration or code landed),
**live** (confirmed on the database, open), **traced** (confirmed by reading
the SQL, not yet checked live), **check** (needs a live test or a decision).

What held up everywhere: every SECURITY DEFINER function in the final state
pins `search_path` and qualifies its references; no file lacks a
`-- migrate:down`; no stale overloads remain callable; every `service_*`
function that takes a user id is revoked from PUBLIC, anon and authenticated;
the access-token hook and the staff grant/revoke core are sound.

## Round 1 — landed

| Finding | Where | Status |
| --- | --- | --- |
| Any signed-in user could call `discordsh.proxy_submit_server` / `proxy_update_server` / `proxy_cast_vote`: list a scam invite under any guild, repoint it, vote without captcha | `20261028120000:494-860` | fixed `20261119100000` (nothing calls them) |
| `forum.moderation_actions` readable by anon: ban reasons, report notes, moderator ids | `20260427210000:1985,2264` | fixed `20261119100000` |
| Role mailboxes (`hostmaster`, `postmaster`, `abuse`, `noreply`, …) claimable as usernames; hostmaster@ passes CA email validation for herbmail.com | banlist rows, `20260911233000` | fixed `20261119100000` (none were taken) |
| workflows: on restart the service ran the definition stored in the row, which any service-role key holder can write | `services/workflows/src/exec.rs` resume | fixed in code: only image-shipped definitions, equal to the stored copy, ever resume |
| workflows: no RLS, `prune(NULL)` deleted runs older than a day, finished runs could be set back to running, unbounded resume read | `20261118120000` | fixed `20261119110000` |

## Round 2 — landed

| Finding | Where | Status |
| --- | --- | --- |
| Four `realtime.messages` policies opened every private channel to anon and signed-in users (one named "service role has full access" named anon); four `public` realtime helpers ran as supabase_admin with no search_path | made outside migrations; found in the live catalog and the Supabase advisor | fixed `20261119120000`, tested on the local kilobase replica with `test-migration.sh` (up, assert, rollback, assert, re-apply) |

Companion tests now exist for all three of today's fix migrations
(`migration-tests/20261119*.test.sql`).

## Round 3 — security, open

| Sev | Finding | Where | Status |
| --- | --- | --- | --- |
| high | Windmill logs into the Supabase database as `postgres`, which is a superuser: any Windmill script or worker that reads its env owns the database | `kube/windmill/manifests/windmill-externalsecret.yaml:52`, `20260707000000` | live (`rolsuper = t`) |
| low | `public.user_search` (returns `pg_shadow` verifiers) was anon-callable on the local replica, where its creator's default privileges name anon. In production dbmate creates it as `postgres`, which has no default privileges in `public` and never had any in these migrations, so `REVOKE ... FROM PUBLIC` was enough; the live ACL is `{postgres, cnpg_pooler_pgbouncer}` | `20260515064554:58-78`, `24be4703` | checked — not exposed in production as far as the catalog can show; access logs could confirm |
| high | `forgejo` and `stalwart` roles are created with `PASSWORD '<name>-local-dev'` when absent; nothing enforces rotation | `20260330210000:32`, `20260807120000:29` | checked — CNPG sets both passwords from Secrets; production does not hold the `-local-dev` ones (#136, 2026-11-30) |
| high | Inbound mail trusts any `Authentication-Results: spf=pass` header, including ones the sender wrote, to mark a message as from a herbmail member | `20260913050000:103-110` | fixed `20261130202433` |
| high | Reply-only outbound is satisfied by a forged inbound row (`from_addr` is the unverified envelope sender) | `20260913080000:74-81` | fixed `20261205194643` |
| medium | Free discord.sh vanity names squattable through unverified listings (5 listings × 3 names per account) | `20261106120000:237-330` | fixed `20261119170000` |
| medium | Verifying a listing hands over ownership but keeps the squatter's webhook URL and signing secret; votes (with voter ids) keep going to them | `20261030120000`, `20261030130000:1034-1166` | fixed `20261119170000` |
| medium | Meme authors can change `asset_url`/title/captions after publication without re-review; INSERT accepts client-set counters; reactions can be moved between memes to inflate counts; saves into others' collections | `20260227220000:292-958` | fixed `20261119180000` |
| medium | `inventory` security policy: a high-value threshold alone is not treated as protected, so a non-2FA session can switch it off | `20260518091000:1379` | fixed `20261221212508` |
| medium | Bridge HMAC proves only knowledge of the secret, which is passed in as an argument; the payload is never matched to the request | `20260518091000:264,505,791` | traced (design) — owner to approve a bridge protocol that carries the signed payload |
| medium | `ALTER DEFAULT PRIVILEGES IN SCHEMA s REVOKE ... FROM PUBLIC` never removes the global EXECUTE-to-PUBLIC default; the next function created without its own REVOKE is callable | many; `20261117110000` | fixed `20261126234129` for `postgres`, which every migration runs as |
| medium | Write paths in `public` (`herbmail_outbound_prepare`, `herbmail_friend_act`, `stalwart_ingest`, `memory_*`) still take the user id from the caller under service_role | `20260912120000`, `20260913080000`, `20261006120000` | traced — owner to choose per caller: id from the JWT, or the `service_*` gate |
| medium | `tracker.find_user_id_by_email` matches unconfirmed emails | `20260616000000:9` | fixed `20261119190000` |
| medium | `forum.service_record_moderation` has no staff check of its own | `20260427210000:3398` | fixed `20261119190000` |
| low | `mc` link requests squat a Minecraft UUID forever; jobboard host check bypassable with `\`; token hook has no exception handler (one error blocks every login); hardening downs re-open holes; data-destroying downs on third-party schemas | various | link requests and host check fixed `20261119190000`, token hook fixed `20261221212509`; the downs are open: those migrations have run and are not edited |

## Round 4 — correctness, open

Landed: permadeath now deletes (the append-only guard lets the profile's own
cascade through) and the staff audit log no longer follows `auth.users`
(`20261119130000`, tested locally).

New: **no user can be deleted today.** `wallet.account.user_id` references
`auth.users` with no ON DELETE rule, and every user gets a wallet account by
trigger; `forum.moderation_actions.moderator_id` and `mc.lot.owner_user_id`
are RESTRICT, and `forum.tags.created_by`, `referral.click.referrer_id` and
`public.realtime_messages.user_id` have no rule. Whether ledger history must
outlive the account is a policy decision (account-deletion requests,
retention) before any of these change.

| Finding | Where | Status |
| --- | --- | --- |
| Firecracker credit holds are not enforced by `service_debit`; spend the held credits elsewhere and settlement fails forever | `20260516094908`, `20260511104220:670-760` | fixed `20261201130000` |
| One listing whose settle raises (unique store product, merge overflow, lock timeout) stops `service_expire_listings` for the whole platform | `20260520124536:281-375` | fixed `20261205103501` |
| Refunds of orders with a twin item always fail: RLS on `inventory.item` has no UPDATE policy for `store_api_owner` | `20261113060000:115-127` | fixed `20261119150000` |
| Withdrawals never expire or cancel; late receipts settle | `20260518091000:655,791` | fixed `20261221212510`: the bridge must settle before it delivers |
| Permadeath never deletes: the append-only trigger on `dungeon_runs` blocks the cascade | `20260509190000`, `20260316210000:278` | fixed `20261119130000` |
| Every forum auction bid with an `end_time` fails its own CHECK (`::TEXT` has no `T`) | `20260427210000:3176,517` | fixed `20261119160000` |
| A user who was ever a staff target or actor cannot be deleted (append-only audit log vs ON DELETE CASCADE) | `20260307210000:126-175` | fixed `20261119130000` |
| Vote toggling inflates `upvotes_received/given`; comment removal decrements counts for drafts | forum | fixed `20261221212506` |
| `mc` saves are last-write-wins; transfers not idempotent; failed builds retried onto a new owner's lot | mc | fixed `20261221212511`, `20261221212512` |
| `gh` poison events never dead-letter; comment mirror can double-post | gh | fixed `20261221212507` |

## Order of work

Round 2 first, highest first. Each fix is its own migration, tested on a
throwaway Postgres 17 with up, re-up and down, then applied through
`dbmate-status` → `dbmate-up`. The Windmill role split and the password
rotations touch running services, so they go one at a time with the owner
of that service. Round 3 follows.

---
audited: 2026-12-18
status: partial
issues: [395]
---

# discordsh SQL audit

Tracked in [#395](https://gitlab.com/kbve/workspace/-/work_items/395).

The `discordsh` schema grew over 20 migrations, from
`20260228000000_discordsh_schema_init` to `20261218042030_discordsh_ad_booking`,
plus 7 mirror files in `schemas/sql/schema/discordsh/` (about 17.5k lines in
all). Each migration was reviewed as its own diff; nobody has read the schema
as a whole. This plan is that read. Fixes go through dbmate as new migrations;
nothing is applied by hand.

## 1. Scope

| Area | Migrations |
| --- | --- |
| Schema, servers, guild vault and tokens | `20260228000000` … `20260614120000` (10) |
| Dungeon profiles | `20260316210000`, `20260409210000`, `20260509190000` |
| Directory and listings | `20261028120000` … `20261031120000` (4) |
| Vanity names | `20261031150000`, `20261106120000`, `20261119170000`, `20261126185320` |
| Ads | `20261205103502`, `20261218042030` |

Mirrors: `discordsh_ads`, `discordsh_directory`, `discordsh_dungeon_profiles`,
`discordsh_list_servers`, `discordsh_servers`, `discordsh_vanity`,
`discordsh_votes`.

## 2. Checklist

Each item is answered per function or table, with the file and line.

1. **Grants.** Every table has RLS on and no grant to `anon` or
   `authenticated` that a function does not stand in for. Every function is
   revoked from `PUBLIC`; anything granted past `service_role` says who calls
   it and why.
2. **Definers.** Every `SECURITY DEFINER` function sets `search_path = ''` and
   schema-qualifies every name. Owner is `service_role` (the schema's
   convention; the few owned by `postgres` each need a reason).
3. **Caller identity.** A function that takes a `p_user_id` is reachable only
   by `service_role`, or checks it against `auth.uid()`. No path lets one user
   act for another.
4. **Money paths.** Every `wallet.service_debit` and `wallet.service_credit`
   call (vanity names, ads, votes if any): an idempotency key per click, the
   debit and the row it pays for in one transaction, no refund that can run
   twice, no charge left behind when the purchase fails.
5. **Locks and races.** Advisory locks are taken in one order across functions
   that share them; capacity and uniqueness are backed by a constraint, not
   only a check.
6. **Secrets.** Guild bot tokens stay in Vault; no function returns a secret to
   a role that does not need it; `bot_get_guild_token` is service-only.
7. **Input.** Text a user sets (names, headlines, summaries) passes
   `discordsh.is_safe_text` or an equal check, with a length cap.
8. **Down migrations.** Each down returns the schema to its prior state and
   does not drop user data silently.
9. **Mirror parity.** Each mirror file matches the latest migration's
   definition of every object it holds. `moon run sql:prod-parity` stays OK.
10. **Dead objects.** Functions nothing calls (no caller in `apps/discordsh`,
    `services`, or another SQL function) are listed for the owner to keep or
    drop.

## 3. Known findings

- **Reject refund missing.** `service_ad_book` tells a buyer "a rejected ad is
  refunded in full", but no staff reject-and-refund function exists
  (`20261218042030`). Not live: nothing calls the booking functions and every
  `ad_slots` row is inactive. It must land before any slot is turned on.
  Fixed as finding A1, and A2 with it.

## 4. How it runs

1. A fresh agent with no prior reading of these files works the checklist and
   writes its findings into section 5, one row each: file:line, item number,
   severity, fix.
2. The owner marks each row fix or keep.
3. Fixes land as dbmate migrations, each with a `migration-tests/` companion,
   tested with `test-migration.sh` before review.
4. `dbmate-status` on main shows only the audit's migrations pending before
   `dbmate-up` is played.

## 5. Findings

Read at `060156603` (before the fixes), on a local kilobase with every
migration applied. Lines are the mirror's at that commit, under
`schemas/sql/schema/`: `ads`, `directory`, `servers` and `dungeon` are
`discordsh/discordsh_*.sql`, `tokens` is `vault/guild_tokens.sql`. "Item" is
the checklist number.

### Fixed in the MR

The owner's merge and `dbmate-up` is the "fix" mark; a row they would rather
keep comes out of its migration first. The migrations are
`20261218204842_discordsh_ad_review` (a),
`20261218204843_discordsh_transfer_and_review_fixes` (b) and
`20261218204844_discordsh_service_only_reads` (c).

| # | Where | Item | Severity | Finding | Fix |
| --- | --- | --- | --- | --- | --- |
| A1 | `ads:187` | 4 | high, not live | Staff cannot reject an ad, so the promised refund has no path. | (a) `service_staff_ad_review` approves, or rejects with a reason; `ad_close` frees the weeks and refunds under the key a cancel uses, so it pays once. |
| B1 | `servers:867` | 6 | high | Verifying a server for a new owner drops the old owner's webhook but keeps their guild tokens, and the bot goes on using them. | (b) Deletes the tokens; the existing trigger deletes their Vault secrets. |
| B2 | `servers:867` | 4 | medium, not live | The same change of owner leaves the old owner's paid ads on a listing that is no longer theirs. | (b) Ads that have not started are cancelled and refunded. |
| B3 | `directory:590` | 7 | medium | An author deletes a review staff hid and posts it again, visible. | (b) A hidden review keeps its row, emptied and still hidden. |
| A3 | `ads:279` | 5 | low, not live | `service_ad_book` reads the listing without a lock, so its owner or status can change before the debit commits. | (a) `FOR SHARE`. |
| A4 | `ads:254` | 4 | low, not live | A reused request key answers "Booked" for another slot or other weeks, and for a booking already refunded. | (a) The replay compares slot and weeks, and refuses an ended booking. |
| B4 | `tokens:165`, `tokens:486` | 5 | low | A second active token for one service surfaces as a raw unique violation. | (b) Refused with a message. |
| B5 | `directory:1427` | 3 | low | `service_put_bot` lets a NULL caller past the owner check, and edits a server as if it were a bot. `kbve-ballot` sends neither. | (b) `IS DISTINCT FROM`, and the kind is checked. |
| B6 | `dungeon:458` | 2 | low | `service_load_profile` is owned by `postgres` for no reason. | (b) Owned by `service_role`. |
| B7 | `servers:111` | 7 | low | The comment on `is_safe_url` says https is required; it allows http. | (b) The comment is corrected, not the check. |
| C1 | `servers:55`, `:393`, `:448`, `:500`, `discordsh_votes.sql:87` | 1 | medium | `anon` and `authenticated` can read four tables over PostgREST, past the NSFW and dead-invite filters of `service_list_listings`. Nothing in this repo reads them. | (c) Policies, grants and schema usage revoked. A reader outside the repo would break. |

### Fixed in the second MR

The owner asked for every remaining item to be resolved. The migrations are
`20261219011927_discordsh_audit_hardening` (d) and
`20261219011928_discordsh_ad_staff` (e).

| # | Where | Item | Severity | Finding | Resolution |
| --- | --- | --- | --- | --- | --- |
| A2 | `ads` | 4 | high, not live | Opening a slot needed the rest of steps 3 and 5 of [the ad slots plan](../discordsh-ad-slots/README.md): a staff queue, a takedown, and the sweep that refunds a booking nobody reviewed in time. | (e) `service_staff_ad_queue`; `service_staff_ad_takedown`, unrefunded for a breach and refunded for unused time otherwise; `service_ad_sweep`, the function ballot's ad job already calls, which starts and ends ads, refunds one still unreviewed 24 hours into its first week, and takes down one whose listing can no longer carry it (gone, hidden, transferred, NSFW, or out of the slot's kind or category), refunded for the time left unless the listing was banned. It locks the listing before the booking, as the other ad paths do. New status `ended` and column `started_at`. |
| D1 | `ads:35` | 4 | medium, not live | Deleting a listing cascades its paid bookings away with no refund. | (e) The booking's key to its listing is `ON DELETE SET NULL`, and a trigger refunds the ads first as the sweep would. A delete cascading from a deleted user is left to the sweep. |
| D2 | `servers:75` | 7 | low | `is_safe_text` says it blocks C1 controls but does not, nor U+061C. | (d) Both refused. No live row holds either (standby, 2026-12-18), so no CHECK fails a later update. |
| D3 | `tokens:186` and the six like it | 3 | low | `auth.role() <> 'service_role'` passes when no JWT is set. | (d) `IS DISTINCT FROM` in the six that remain. |
| D4 | `tokens:560` | 6 | low | `bot_get_guild_token` serves a banned listing's token, though `verify_guild_owner` refuses its owner. | (d) A banned listing's tokens are not served. |
| D5 | `directory:201` | 1 | low | `moderation_log` can be updated and deleted by `service_role`. | (d) Append-only, by trigger and grant. A deleted listing or user still nulls its key. |
| D6 | `servers:590`, `servers:765`, `discordsh_votes.sql:240`, `tokens:289`, `dungeon:763`, `dungeon:837` | 10 | low | Nothing that works calls `proxy_submit_server`, `proxy_update_server`, `proxy_cast_vote`, `service_get_guild_token`, `service_load_profile_by_auth` or `service_link_auth`. | (d) The first four are dropped. The two dungeon functions stay: [SQL_DUNGEON](../../../apps/discordsh/SQL_DUNGEON.md) builds cross-door play on them. |
| D7 | `services/functions/deno/functions/discordsh/{server,vote}.ts` | 10 | low | These edge functions call functions that do not exist. | Removed, with the generated `submit-schema.ts` only `server.ts` imported. |
| D8 | `20260302000000:693` | 8 | low | The down drops `guild_tokens` as a table, so no trigger fires and its Vault secrets are orphaned. | Kept for now, waiting for the owner's word: applied files are not edited, and no job rolls production back; only `dbmate-up` runs there. |
| D9 | `20260228000000:774`, `20260316210000:586`, `20261030130000:1838` | 8 | low | The downs drop user data with no guard. | Kept for now, as D8. Never roll back past them on production. |
| D10 | `20260614120000:133` | 8 | low | The down restores a direct write to `vault.secrets`. | Kept for now, as D8. |

### Checked and clean

- **Grants (1).** RLS is on for every table and no function in the schema is
  executable by `anon` or `authenticated`. C1 was the only exception.
- **Definers (2).** Every function sets `search_path = ''`. The other definers
  owned by `postgres` have a reason: the guild token functions need Vault, and
  `service_list_reviews` reads `profile.username`.
- **Money (4).** A vanity claim, renewal, settlement and reclaim each debit or
  refund in the transaction that changes the name, under one key.
- **Races (5).** Ad capacity is the primary key of `ad_booking_weeks`; vote,
  bump, favorite and report caps hold a per-user lock.
- **Downs (8).** Rolled back one at a time to `20260511104220`, where the wallet
  schema stops it, and compared with the schema on the way up: every down
  restores the shape. The one difference is wanted: `20261119100000` does not
  give `authenticated` back the three `proxy_*` functions. Downs older than
  that, D8 and part of D9 among them, were read, not run.
- **Parity (9).** `mirror-check` is OK for `discordsh` and `vault`, with the new
  migrations and mirrors.

### Before the status is `done`

The owner marks D8 to D10 (step 2 of section 4). The old downs are kept for
now, for the reason in the table. It is the same question as point 8 of
[#136](https://gitlab.com/kbve/workspace/-/work_items/136): downs that re-open
holes or destroy data.

### What is finished

1. !1334 merged on 2026-12-23 and `dbmate-up` applied (d) and (e) the same day
   at 21:32 UTC.
2. `moon run sql:prod-parity` was OK on 2026-12-18 after (a), (b) and (c)
   applied: 6240 facts match.
3. It was OK again on 2026-12-24 at 00:41 UTC, after (d) and (e): 6270 facts
   match, 667 of them naming `discordsh`, between the standby
   `supabase-cluster-10` and a replica built from the 220 migrations on main at
   `e3e2466e5`. `mirror-check` was OK for every schema in the same run.

The edge release that drops the D7 handlers is still to be cut. The live edge
0.1.63 has them, and they call functions that do not exist.

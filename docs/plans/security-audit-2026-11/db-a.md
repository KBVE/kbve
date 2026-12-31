# Supabase audit A: schemas public, discordsh, forum, meme

Date: 2026-11-12. Read-only catalog review of `supabase-cluster-2` (primary), database `supabase`.
Live DB is at dbmate version `20261113020000`; the fixes it carries were treated as already applied, and
everything below is what is still live after them. Nothing was written. Row contents were never selected;
the only counts taken are noted inline. REST checks were anon `GET ?limit=1`, status code plus row count only.

No Critical or High findings. The RLS posture in these four schemas is sound: every table has RLS enabled,
discordsh is column-grant-limited and read-only for anon/authenticated, every authenticated-executable
SECURITY DEFINER function derives identity from `auth.uid()` (directly or via `private.proxy_*_caller_account`,
`inventory.caller_account`, `wallet.proxy_ensure_user_account`, `mc.proxy_*`), and every definer function that
anon/authenticated can execute pins `search_path=""`. Anon executes none of them except the four
intentional `proxy_*_readonly` reads and `meme` trigger functions (see L5).

## Findings

| # | Sev | Object | Who can do what | Evidence | Introduced by |
|---|-----|--------|-----------------|----------|---------------|
| M1 | Medium | `public.realtime_messages` policy `authenticated_users_read_messages` | Any signed-up user reads every row on every topic (`USING (true)`); no topic membership check. 2 rows today. | `select qual from pg_policies where tablename='realtime_messages' and cmd='SELECT'` → `true` | `schemas/sql/schema/realtime/realtime_schema.sql:119` (pre-dbmate baseline, also re-created by `schema/realtime/realtime_rls.sql:83`); not touched by 20261113020000 |
| M2 | Medium | `meme.memes` UPDATE (`authenticated_update_own` + full-column UPDATE grant) | Author can change content columns (`asset_url`, `thumbnail_url`, `title`, `captions`, `alt_text`, `source_url`, `tags`, `template_id`, dimensions) of a meme already in review or published, without a status change, so moderation approves one image and serves another. `protect_memes_columns` locks counters/author only; `enforce_meme_status_transition` only fires on status change. 0 rows today (latent). | `information_schema.role_column_grants` (UPDATE on all 24 columns to authenticated); `pg_get_functiondef('meme.protect_memes_columns'::regproc)` | `20260227220000_meme_schema_init.sql` |
| M3 | Medium | `meme.memes` INSERT | Author inserts with arbitrary `view_count`, `reaction_count`, `share_count`, `comment_count`, `save_count`, `published_at`, `content_hash`. Protect trigger is `BEFORE UPDATE` only. Lets ranking/trending be seeded and a forged `content_hash` sidestep any hash-based duplicate/ban check. | column INSERT grants; `pg_trigger` shows `trigger_memes_protect_columns` UPDATE-only | `20260227220000_meme_schema_init.sql` |
| L1 | Low | `public.realtime_messages` grants | anon and authenticated hold table-level `ALL` (incl. TRUNCATE, TRIGGER, REFERENCES) and `UPDATE` on `realtime_messages_id_seq`. TRUNCATE ignores RLS. Not reachable through PostgREST today, so defense-in-depth only. Source is the `supabase_admin` default ACL in `public` (I1). | `information_schema.role_table_grants`; `has_sequence_privilege('anon','public.realtime_messages_id_seq','UPDATE')` = t | table owned by `supabase_admin`, created under its default ACL; `schema/realtime/realtime_rls.sql:118` adds `GRANT ALL ... TO authenticated` |
| L2 | Low | `meme.meme_reports` INSERT | Reporter may set `resolved`, `resolved_at`, `resolved_by`, `resolution_note` on their own report (file it pre-resolved, attribute a resolution to any user id). | column INSERT grants; policy WITH CHECK only `reporter_id = auth.uid()` | `20260227220000_meme_schema_init.sql` |
| L3 | Low | `meme.meme_comments`, `meme.meme_collections` INSERT | Counters (`reaction_count`, `reply_count`, `meme_count`) settable on insert; protect triggers are UPDATE-only. | column INSERT grants; `pg_trigger` | `20260227220000_meme_schema_init.sql` |
| L4 | Low | `meme.meme_reactions` UPDATE | Owner can change `meme_id` (and `created_at` is reset by trigger, but `meme_id` is not); counter trigger fires on INSERT/DELETE only, so moving a reaction leaves `memes.reaction_count` drifted on both rows. | UPDATE grant includes `meme_id`; `trigger_meme_reactions_counter` not on UPDATE | `20260227220000_meme_schema_init.sql` |
| L5 | Low | `meme.*` trigger functions (`protect_*`, `trg_*_counter`, `enforce_meme_status_transition`, `update_updated_at_column`) | SECURITY DEFINER and EXECUTE granted to anon/authenticated. Trigger functions cannot be invoked as RPC, so hygiene only. | `has_function_privilege('anon', oid, 'EXECUTE')` = t, `prosecdef` = t | `20260227220000_meme_schema_init.sql` (PUBLIC execute never revoked) |
| L6 | Low | `meme.meme_comments` SELECT (`anon_select_comments`, `authenticated_select_comments` = `true`) | Comments on unpublished/rejected/removed memes are readable by anyone; the parent meme itself is hidden by `memes` RLS. | `pg_policies` | `20260227220000_meme_schema_init.sql` |
| L7 | Low | `forum.thread_tags`, `forum.attachments`, `forum.reactions`, `forum.auction_bids` SELECT (`USING true`) | Children of draft/pending/removed threads and removed comments stay readable (thread ids, tags, attachment URLs + uploader_id, bids). Parent rows are hidden by `threads_select` / `comments_select`. 0 tag rows on hidden threads today. | `pg_policies`; anon GET `forum/thread_tags?limit=1` → 200, 1 row | `20260427210000_forum_schema_init.sql` (`schema/forum/forum_core.sql`, `forum_engagement.sql`) |
| L8 | Low | `forum.is_staff(uuid)` | Authenticated can probe any uuid for staff membership. Mitigated: moderator ids are already public via `moderation_actions` and `spaces.moderator_ids`. (`forum.is_user_banned(uuid)` is the same shape but must stay executable because `threads_author_insert`/`comments_author_insert` call it, and ban status is already implied by `public_user_profiles`.) | `has_function_privilege('authenticated','forum.is_staff(uuid)','EXECUTE')` = t | `20260429210000_forum_staff_comment_rpcs.sql:53` |
| L9 | Low | `public.cleanup_old_realtime_messages`, `get_active_realtime_topics`, `get_user_accessible_topics`, `send_system_message`, `user_search` | SECURITY DEFINER with no `search_path`. Not executable by anon/authenticated after 20261113020000, so only reachable by privileged roles. | `proconfig is null and prosecdef` | realtime baseline (`schema/realtime/`), `user_search` pre-dbmate |
| I1 | Info | `pg_default_acl` for `supabase_admin` in `public` | Any future table/sequence/function `supabase_admin` creates in `public` is born with ALL to anon/authenticated (stock Supabase). Today every `public` table has RLS on and the views/matview have no grants, so nothing is exposed by it now. | `select * from pg_default_acl where defaclnamespace='public'::regnamespace` | Supabase image default |

## Proposed fix (one migration, not applied)

```sql
-- migrate:up

-- M1: realtime reads follow topic access, not everyone.
-- get_user_accessible_topics() exists but is definer without search_path; pin it first.
ALTER FUNCTION public.get_user_accessible_topics() SET search_path = '';
ALTER FUNCTION public.get_active_realtime_topics(integer) SET search_path = '';
ALTER FUNCTION public.cleanup_old_realtime_messages(integer) SET search_path = '';
ALTER FUNCTION public.send_system_message(text, jsonb) SET search_path = '';
ALTER FUNCTION public.user_search(text) SET search_path = '';            -- L9
-- (bodies must schema-qualify every reference after this; check each before applying)

DROP POLICY IF EXISTS authenticated_users_read_messages ON public.realtime_messages;
CREATE POLICY authenticated_users_read_messages ON public.realtime_messages
    FOR SELECT TO authenticated
    USING (user_id = (SELECT auth.uid()));
-- If shared topics must be readable, widen with an explicit membership table, never USING (true).

-- L1: least privilege on the table and its sequence.
REVOKE ALL ON public.realtime_messages FROM anon;
REVOKE TRUNCATE, TRIGGER, REFERENCES ON public.realtime_messages FROM authenticated;
REVOKE ALL ON SEQUENCE public.realtime_messages_id_seq FROM anon;
REVOKE UPDATE ON SEQUENCE public.realtime_messages_id_seq FROM authenticated;

-- M2: content is frozen once a meme leaves draft.
CREATE OR REPLACE FUNCTION meme.protect_memes_columns()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    IF current_setting('role') = 'service_role' THEN RETURN NEW; END IF;
    NEW.author_id      := OLD.author_id;
    NEW.view_count     := OLD.view_count;
    NEW.reaction_count := OLD.reaction_count;
    NEW.share_count    := OLD.share_count;
    NEW.comment_count  := OLD.comment_count;
    NEW.save_count     := OLD.save_count;
    NEW.published_at   := OLD.published_at;
    NEW.content_hash   := OLD.content_hash;
    IF OLD.status <> 1 THEN
        NEW.asset_url     := OLD.asset_url;
        NEW.thumbnail_url := OLD.thumbnail_url;
        NEW.source_url    := OLD.source_url;
        NEW.title         := OLD.title;
        NEW.alt_text      := OLD.alt_text;
        NEW.captions      := OLD.captions;
        NEW.tags          := OLD.tags;
        NEW.template_id   := OLD.template_id;
        NEW.format        := OLD.format;
        NEW.width         := OLD.width;
        NEW.height        := OLD.height;
        NEW.file_size     := OLD.file_size;
    END IF;
    RETURN NEW;
END;
$$;

-- M3, L2, L3: server-owned columns are not client-insertable.
REVOKE INSERT ON meme.memes FROM authenticated;
GRANT INSERT (id, author_id, title, asset_url, thumbnail_url, source_url, alt_text, captions,
              tags, template_id, format, width, height, file_size, status)
    ON meme.memes TO authenticated;
-- content_hash: compute in a service path; if the client must send it, keep it but never trust it for bans.

REVOKE INSERT ON meme.meme_reports FROM authenticated;
GRANT INSERT (id, meme_id, reporter_id, reason, detail) ON meme.meme_reports TO authenticated;

REVOKE INSERT ON meme.meme_comments FROM authenticated;
GRANT INSERT (id, meme_id, author_id, parent_id, body) ON meme.meme_comments TO authenticated;

REVOKE INSERT ON meme.meme_collections FROM authenticated;
GRANT INSERT (id, owner_id, name, description, is_public, cover_meme_id) ON meme.meme_collections TO authenticated;

-- Column grants: also narrow UPDATE so the triggers are a second line, not the only one.
REVOKE UPDATE ON meme.memes FROM authenticated;
GRANT UPDATE (title, asset_url, thumbnail_url, source_url, alt_text, captions, tags,
              template_id, format, width, height, file_size, status)
    ON meme.memes TO authenticated;

-- L4: a reaction stays on the meme it was cast on.
REVOKE UPDATE ON meme.meme_reactions FROM authenticated;
GRANT UPDATE (reaction) ON meme.meme_reactions TO authenticated;

-- L5: trigger functions need no caller EXECUTE.
DO $$
DECLARE f regprocedure;
BEGIN
    FOR f IN SELECT p.oid::regprocedure FROM pg_proc p
              WHERE p.pronamespace = 'meme'::regnamespace AND p.prorettype = 'trigger'::regtype
    LOOP
        EXECUTE format('REVOKE EXECUTE ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
    END LOOP;
END $$;

-- L6: comments follow their meme's visibility.
DROP POLICY IF EXISTS anon_select_comments ON meme.meme_comments;
CREATE POLICY anon_select_comments ON meme.meme_comments FOR SELECT TO anon
    USING (EXISTS (SELECT 1 FROM meme.memes m WHERE m.id = meme_id AND m.status = 3));
DROP POLICY IF EXISTS authenticated_select_comments ON meme.meme_comments;
CREATE POLICY authenticated_select_comments ON meme.meme_comments FOR SELECT TO authenticated
    USING (EXISTS (SELECT 1 FROM meme.memes m WHERE m.id = meme_id
                   AND (m.status = 3 OR m.author_id = (SELECT auth.uid())))
           OR author_id = (SELECT auth.uid()));

-- L7: forum children inherit parent visibility. The EXISTS runs as the caller, so
-- threads_select / comments_select RLS does the filtering.
DROP POLICY IF EXISTS thread_tags_public_read ON forum.thread_tags;
CREATE POLICY thread_tags_public_read ON forum.thread_tags FOR SELECT TO anon, authenticated
    USING (EXISTS (SELECT 1 FROM forum.threads t WHERE t.id = thread_id));
DROP POLICY IF EXISTS auction_bids_public_read ON forum.auction_bids;
CREATE POLICY auction_bids_public_read ON forum.auction_bids FOR SELECT TO anon, authenticated
    USING (EXISTS (SELECT 1 FROM forum.threads t WHERE t.id = thread_id));
-- attachments / reactions: same shape keyed on (parent_kind, parent_id) -> threads or comments.
-- thread_tags_resolved is a definer view over thread_tags; add WITH (security_invoker = true) so it
-- inherits the new policy.
ALTER VIEW forum.thread_tags_resolved SET (security_invoker = true);

-- L8: staff check only for oneself.
REVOKE EXECUTE ON FUNCTION forum.is_staff(uuid) FROM authenticated;
-- callers use public.is_staff() (derives auth.uid()); confirm no invoker-side policy needs the uuid form.

-- I1: stop public from auto-granting to API roles on new objects.
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA public REVOKE ALL ON TABLES    FROM anon, authenticated;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA public REVOKE ALL ON SEQUENCES FROM anon, authenticated;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA public REVOKE ALL ON FUNCTIONS FROM anon, authenticated;
-- Caution: Supabase upgrades may assume these defaults; test on a branch DB first.

-- migrate:down
-- (restore previous policies/grants verbatim from 20260227220000 / 20260427210000 / realtime baseline)
```

Check before applying: the meme web client's insert/update payloads (column lists above must cover what it
sends, or PostgREST returns 42501); whether anything reads `realtime_messages` across users on purpose; and
the bodies of the realtime helpers before pinning `search_path=''`.

## Reviewed and intentionally not flagged

- `discordsh.listings` / `servers` / `bots` / `listing_vote_months`: anon/authenticated SELECT with column grants
  that exclude owner ids, reporter data and tokens; rows limited to `status = 1`. All writes go through
  `discordsh.proxy_*` (authenticated, derive `auth.uid()`; `service_update_server` checks the owner) or
  `service_*` (service_role only). Everything else in discordsh (`guild_tokens`, `votes`, `reviews`, `reports`,
  `vanities`, `dungeon_*`, ...) has no anon/authenticated grant.
- `forum.moderation_actions` public read: documented as "transparency by default" in the init migration.
  Note it publishes `moderator_id`, `reason` and `metadata_json`; keep PII out of `metadata_json`.
- `forum.public_user_profiles`: definer view (no `security_invoker`) over the locked `forum_user_profiles`, on
  purpose; exposes a fixed column subset, hides banned users, no email/auth fields. `last_active_at` is the
  only privacy-relevant column.
- `forum` writes: authenticated has no INSERT/UPDATE on threads/comments/votes (RPC-only); `bookmarks`,
  `thread_subscriptions`, `user_follows`, `notifications(read_at)` are self-scoped with WITH CHECK.
- `meme` public reads of `meme_user_profiles`, `meme_follows`, `meme_reactions`, `meme_card_stats`,
  `meme_player_stats`, `meme_templates`, published `memes`, completed `battle_results`: public social/game data.
  `meme_deck_cards` lets a deck hold any card in `meme_card_stats`; no ownership table exists to check against.
- `public` definer RPCs executable by authenticated (`herbmail_*`, `*_api_token`, `is_staff()`,
  `staff_permissions()`, `proxy_wallet_*`, `proxy_market_*`, `proxy_inventory_*`, `proxy_store_*`, `proxy_*lot*`,
  `proxy_*link*`): all derive identity from `auth.uid()`, all pin `search_path=""`. `set_api_token` is
  service-role-gated. The four anon `proxy_*_readonly` store/market reads are intentional.
- `public.matview_*`, `sample_stats`: no anon/authenticated grants.

REST confirmation (anon, `limit=1`): `public/realtime_messages` 200, 0 rows (no anon policy, as expected);
`forum/moderation_actions` 200, 1 row; `forum/public_user_profiles` 200, 1 row; `forum/thread_tags` 200, 1 row;
`forum/attachments` 200, 0 rows; `meme/meme_follows` 200, 0 rows.

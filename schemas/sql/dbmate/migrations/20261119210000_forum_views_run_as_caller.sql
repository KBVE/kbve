-- migrate:up

-- The advisor's two ERROR-level lints (security_definer_view): both forum
-- views anon can read ran with their owner's rights, past every policy.

-- thread_tags_resolved mapped every thread to its tags, drafts, pending and
-- removed ones included, so anyone with the anon key could list hidden
-- threads and how they were tagged. Run as the caller and joined to
-- forum.threads, it shows what threads_select lets that caller see: public
-- statuses for everyone, and an author's own drafts to the author.
CREATE OR REPLACE VIEW forum.thread_tags_resolved
WITH (security_invoker = true) AS
SELECT tt.thread_id,
       t.canonical_id AS tag_id
  FROM forum.thread_tags tt
  JOIN forum.tags t ON t.id = tt.tag_id
  JOIN forum.threads th ON th.id = tt.thread_id;

-- public_user_profiles is meant to be public: fourteen columns of
-- forum_user_profiles, banned users hidden. As a caller-rights view the
-- caller needs those columns, granted here one by one, and the ban filter
-- moves into a policy: a policy's expression is not checked against the
-- caller's column grants, so is_banned, ban_reason and the rest stay unread.
GRANT SELECT (user_id, karma, post_count, comment_count, upvotes_received,
              downvotes_received, signature, flair_id, flair_text, rank_id,
              badge_ids, joined_forum_at, last_active_at, trust_level)
    ON forum.forum_user_profiles TO anon, authenticated;

DROP POLICY IF EXISTS forum_user_profiles_public_read ON forum.forum_user_profiles;
CREATE POLICY forum_user_profiles_public_read ON forum.forum_user_profiles
    FOR SELECT TO anon, authenticated
    USING (NOT (is_banned = true AND (ban_expires_at IS NULL OR ban_expires_at > now())));

CREATE OR REPLACE VIEW forum.public_user_profiles
WITH (security_invoker = true) AS
SELECT user_id, karma, post_count, comment_count, upvotes_received,
       downvotes_received, signature, flair_id, flair_text, rank_id,
       badge_ids, joined_forum_at, last_active_at, trust_level
  FROM forum.forum_user_profiles;

NOTIFY pgrst, 'reload schema';

-- migrate:down

CREATE OR REPLACE VIEW forum.public_user_profiles
WITH (security_invoker = false) AS
SELECT user_id, karma, post_count, comment_count, upvotes_received,
       downvotes_received, signature, flair_id, flair_text, rank_id,
       badge_ids, joined_forum_at, last_active_at, trust_level
  FROM forum.forum_user_profiles
 WHERE NOT (is_banned = true AND (ban_expires_at IS NULL OR ban_expires_at > now()));

DROP POLICY IF EXISTS forum_user_profiles_public_read ON forum.forum_user_profiles;

REVOKE SELECT (user_id, karma, post_count, comment_count, upvotes_received,
               downvotes_received, signature, flair_id, flair_text, rank_id,
               badge_ids, joined_forum_at, last_active_at, trust_level)
    ON forum.forum_user_profiles FROM anon, authenticated;

-- CREATE OR REPLACE cannot drop a join, so the old shape is rebuilt.
DROP VIEW forum.thread_tags_resolved;
CREATE VIEW forum.thread_tags_resolved AS
SELECT tt.thread_id,
       t.canonical_id AS tag_id
  FROM forum.thread_tags tt
  JOIN forum.tags t ON t.id = tt.tag_id;
GRANT SELECT ON forum.thread_tags_resolved TO anon, authenticated;
GRANT ALL ON forum.thread_tags_resolved TO service_role;

NOTIFY pgrst, 'reload schema';

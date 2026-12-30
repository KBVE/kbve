-- Companion test fixtures for 20261221212506_forum_counters_follow_votes_and_drafts.
-- Run via: ./test-migration.sh 20261221212506_forum_counters_follow_votes_and_drafts
--
-- After up: counters inflated before it read what the vote rows say, a vote
-- flipped or taken back comes off again on threads and comments alike, a
-- self-vote is given but not received, and removing a draft leaves
-- comment_count alone while removing a posted comment lowers it.
-- After down: toggling inflates and a removed draft is subtracted again.

-- SEED

DROP TABLE IF EXISTS public.__forum_counters_fixture;
CREATE TABLE public.__forum_counters_fixture (k TEXT PRIMARY KEY, v TEXT NOT NULL);
INSERT INTO public.__forum_counters_fixture (k, v)
SELECT k, gen_random_uuid()::text FROM unnest(ARRAY['staff', 'author', 'voter']) AS k;

INSERT INTO auth.users (id) SELECT v::uuid FROM public.__forum_counters_fixture;
INSERT INTO staff.members (user_id, permissions)
SELECT v::uuid, x'00001002'::int FROM public.__forum_counters_fixture WHERE k = 'staff';

INSERT INTO forum.spaces (slug, name) VALUES ('test-forum-counters', 'Forum counters')
ON CONFLICT (slug) DO NOTHING;

WITH t AS (
    INSERT INTO forum.threads (title, body, author_id, space_id, comment_count)
    SELECT 'counters', 'body', (SELECT v FROM public.__forum_counters_fixture WHERE k = 'author')::uuid,
           (SELECT id FROM forum.spaces WHERE slug = 'test-forum-counters'), 2
    RETURNING id
)
INSERT INTO public.__forum_counters_fixture (k, v) SELECT 'thread', id FROM t;

WITH c AS (
    INSERT INTO forum.comments (body, author_id, thread_id, status)
    SELECT k, (SELECT v FROM public.__forum_counters_fixture WHERE k = 'author')::uuid,
           (SELECT v FROM public.__forum_counters_fixture WHERE k = 'thread'),
           (CASE WHEN k LIKE 'draft%' THEN 'draft' ELSE 'active' END)::forum.comment_status
      FROM unnest(ARRAY['posted_a', 'posted_b', 'draft_a', 'draft_b', 'draft_c']) AS k
    RETURNING id, body
)
INSERT INTO public.__forum_counters_fixture (k, v) SELECT body, id FROM c;

-- One standing thread vote, counted three times by the toggling.
DO $$
DECLARE
    v_author UUID := (SELECT v FROM public.__forum_counters_fixture WHERE k = 'author');
    v_voter  UUID := (SELECT v FROM public.__forum_counters_fixture WHERE k = 'voter');
    v_thread TEXT := (SELECT v FROM public.__forum_counters_fixture WHERE k = 'thread');
BEGIN
    PERFORM forum.service_ensure_user_profile(v_author);
    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'up');
    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'down');
    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'up');
    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'cleared');
    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'up');
    IF (SELECT upvotes_received FROM forum.forum_user_profiles WHERE user_id = v_author) <> 3 THEN
        RAISE EXCEPTION 'fail: the seed did not inflate the counters';
    END IF;
END
$$;

-- ASSERT_AFTER_UP

CREATE OR REPLACE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__forum_counters_fixture WHERE k = p_k $$;

-- 'voter up/down given, author up/down received, author karma'
CREATE OR REPLACE FUNCTION pg_temp.tally() RETURNS TEXT
LANGUAGE sql AS $$
    SELECT concat_ws(' ', g.upvotes_given, g.downvotes_given, r.upvotes_received, r.downvotes_received, r.karma)
      FROM forum.forum_user_profiles g, forum.forum_user_profiles r
     WHERE g.user_id = pg_temp.fx('voter')::uuid AND r.user_id = pg_temp.fx('author')::uuid
$$;

CREATE OR REPLACE FUNCTION pg_temp.expect(p_step TEXT, p_want TEXT) RETURNS VOID
LANGUAGE plpgsql AS $$
BEGIN
    IF pg_temp.tally() IS DISTINCT FROM p_want THEN
        RAISE EXCEPTION 'fail: % gives % rather than %', p_step, pg_temp.tally(), p_want;
    END IF;
END
$$;

DO $$
DECLARE
    v_voter   UUID := pg_temp.fx('voter');
    v_author  UUID := pg_temp.fx('author');
    v_thread  TEXT := pg_temp.fx('thread');
    v_comment TEXT := pg_temp.fx('posted_a');
BEGIN
    PERFORM pg_temp.expect('the recount', '1 0 1 0 1');

    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'up');
    PERFORM pg_temp.expect('the same thread vote again', '1 0 1 0 1');
    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'down');
    PERFORM pg_temp.expect('a flipped thread vote', '0 1 0 1 -1');
    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'cleared');
    PERFORM pg_temp.expect('a cleared thread vote', '0 0 0 0 0');

    PERFORM forum.service_cast_comment_vote(v_voter, v_comment, 'up');
    PERFORM pg_temp.expect('a comment vote', '1 0 1 0 1');
    PERFORM forum.service_cast_comment_vote(v_voter, v_comment, 'down');
    PERFORM pg_temp.expect('a flipped comment vote', '0 1 0 1 -1');
    PERFORM forum.service_cast_comment_vote(v_voter, v_comment, 'cleared');
    PERFORM pg_temp.expect('a cleared comment vote', '0 0 0 0 0');

    -- A counter already at zero stays there.
    PERFORM forum.service_cast_comment_vote(v_voter, v_comment, 'up');
    UPDATE forum.forum_user_profiles SET upvotes_received = 0 WHERE user_id = v_author;
    PERFORM forum.service_cast_comment_vote(v_voter, v_comment, 'cleared');
    PERFORM pg_temp.expect('a vote cleared off a zero counter', '0 0 0 0 0');

    PERFORM forum.service_cast_thread_vote(v_author, v_thread, 'up');
    PERFORM pg_temp.expect('a self-vote', '0 0 0 0 0');
    IF (SELECT upvotes_given FROM forum.forum_user_profiles WHERE user_id = v_author) <> 1 THEN
        RAISE EXCEPTION 'fail: a self-vote was not counted as given';
    END IF;
    PERFORM forum.service_cast_thread_vote(v_author, v_thread, 'cleared');
END
$$;

DO $$
DECLARE
    v_staff  UUID := pg_temp.fx('staff');
    v_thread TEXT := pg_temp.fx('thread');
BEGIN
    PERFORM forum.service_staff_remove_comment(v_staff, pg_temp.fx('draft_a'));
    PERFORM forum.service_record_moderation(v_staff, 'comment_remove', 'comment', pg_temp.fx('draft_b'));
    IF (SELECT comment_count FROM forum.threads WHERE id = v_thread) <> 2 THEN
        RAISE EXCEPTION 'fail: removing a draft changed comment_count';
    END IF;
    IF (SELECT count(*) FROM forum.comments WHERE thread_id = v_thread AND status = 'removed') <> 2 THEN
        RAISE EXCEPTION 'fail: a draft was not removed';
    END IF;

    PERFORM forum.service_staff_remove_comment(v_staff, pg_temp.fx('posted_a'));
    PERFORM forum.service_record_moderation(v_staff, 'comment_remove', 'comment', pg_temp.fx('posted_b'));
    PERFORM forum.service_record_moderation(v_staff, 'comment_remove', 'comment', pg_temp.fx('posted_b'));
    IF (SELECT comment_count FROM forum.threads WHERE id = v_thread) <> 0 THEN
        RAISE EXCEPTION 'fail: removing posted comments did not lower comment_count once each';
    END IF;
    PERFORM forum.service_record_moderation(v_staff, 'comment_restore', 'comment', pg_temp.fx('posted_b'));
    PERFORM forum.service_record_moderation(v_staff, 'comment_restore', 'comment', pg_temp.fx('posted_a'));
    IF (SELECT comment_count FROM forum.threads WHERE id = v_thread) <> 2 THEN
        RAISE EXCEPTION 'fail: restoring did not raise comment_count';
    END IF;

    BEGIN
        PERFORM forum.service_staff_remove_comment(v_staff, pg_temp.fx('draft_a'));
        RAISE EXCEPTION 'fail: a removed comment was removed again';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%already removed' THEN RAISE; END IF;
    END;
END
$$;

-- ASSERT_AFTER_DOWN

CREATE OR REPLACE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__forum_counters_fixture WHERE k = p_k $$;

DO $$
DECLARE
    v_voter  UUID := pg_temp.fx('voter');
    v_thread TEXT := pg_temp.fx('thread');
BEGIN
    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'up');
    PERFORM forum.service_cast_thread_vote(v_voter, v_thread, 'cleared');
    IF (SELECT upvotes_given FROM forum.forum_user_profiles WHERE user_id = v_voter) <> 1 THEN
        RAISE EXCEPTION 'fail: down still takes a cleared vote off';
    END IF;

    PERFORM forum.service_staff_remove_comment(pg_temp.fx('staff')::uuid, pg_temp.fx('draft_c'));
    IF (SELECT comment_count FROM forum.threads WHERE id = v_thread) <> 1 THEN
        RAISE EXCEPTION 'fail: down still spares comment_count for a draft';
    END IF;
END
$$;

DELETE FROM staff.members WHERE user_id = (SELECT v FROM public.__forum_counters_fixture WHERE k = 'staff')::uuid;
DROP TABLE IF EXISTS public.__forum_counters_fixture;

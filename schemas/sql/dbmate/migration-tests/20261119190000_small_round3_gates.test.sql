-- Companion test fixtures for 20261119190000_small_round3_gates.
-- Run via: ./test-migration.sh 20261119190000_small_round3_gates
--
-- After up: only staff record moderation actions, an expired unverified link
-- request gives its Minecraft UUID up, an unconfirmed email finds no user,
-- and a backslash or '@' cannot smuggle a host past a pinned link kind.
-- After down: each hole is back.

-- SEED

DROP TABLE IF EXISTS public.__round3_fixture;
CREATE TABLE public.__round3_fixture (k TEXT PRIMARY KEY, v TEXT NOT NULL);
INSERT INTO public.__round3_fixture (k, v) VALUES
    ('staff', gen_random_uuid()::text),
    ('author', gen_random_uuid()::text),
    ('mc_a', gen_random_uuid()::text),
    ('mc_b', gen_random_uuid()::text),
    ('mc_c', gen_random_uuid()::text),
    ('unconfirmed', gen_random_uuid()::text),
    ('confirmed', gen_random_uuid()::text),
    ('mc_uuid_up', replace(gen_random_uuid()::text, '-', '')),
    ('mc_uuid_down', replace(gen_random_uuid()::text, '-', '')),
    ('email_confirmed', 'r3c-' || substr(md5(random()::text), 1, 10) || '@example.com'),
    ('email_unconfirmed', 'r3u-' || substr(md5(random()::text), 1, 10) || '@example.com');

INSERT INTO auth.users (id)
SELECT v::uuid FROM public.__round3_fixture WHERE k IN ('staff', 'author', 'mc_a', 'mc_b', 'mc_c');
INSERT INTO auth.users (id, email, email_confirmed_at, created_at)
SELECT (SELECT v FROM public.__round3_fixture WHERE k = 'confirmed')::uuid,
       (SELECT v FROM public.__round3_fixture WHERE k = 'email_confirmed'), now(), now();
INSERT INTO auth.users (id, email, email_confirmed_at, created_at)
SELECT (SELECT v FROM public.__round3_fixture WHERE k = 'unconfirmed')::uuid,
       (SELECT v FROM public.__round3_fixture WHERE k = 'email_unconfirmed'), NULL, now();

INSERT INTO staff.members (user_id, permissions)
SELECT v::uuid, x'00001002'::int FROM public.__round3_fixture WHERE k = 'staff';

INSERT INTO forum.spaces (slug, name) VALUES ('test-round3-gates', 'Round 3 gates')
ON CONFLICT (slug) DO NOTHING;
WITH t AS (
    INSERT INTO forum.threads (title, body, author_id, space_id)
    SELECT 'lock me ' || n, 'body',
           (SELECT v FROM public.__round3_fixture WHERE k = 'author')::uuid,
           (SELECT id FROM forum.spaces WHERE slug = 'test-round3-gates')
      FROM generate_series(1, 2) n
    RETURNING id, title
)
INSERT INTO public.__round3_fixture (k, v)
SELECT CASE WHEN title = 'lock me 1' THEN 'thread_up' ELSE 'thread_down' END, id FROM t;

-- ASSERT_AFTER_UP

CREATE OR REPLACE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__round3_fixture WHERE k = p_k $$;

DO $$
BEGIN
    BEGIN
        PERFORM forum.service_record_moderation(pg_temp.fx('author')::uuid, 'thread_lock', 'thread', pg_temp.fx('thread_up'));
        RAISE EXCEPTION 'fail: a non-staff caller recorded a moderation action';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE 'only staff%' THEN RAISE; END IF;
    END;
    PERFORM forum.service_record_moderation(pg_temp.fx('staff')::uuid, 'thread_lock', 'thread', pg_temp.fx('thread_up'));
    IF NOT (SELECT locked FROM forum.threads WHERE id = pg_temp.fx('thread_up')) THEN
        RAISE EXCEPTION 'fail: staff could not lock a thread';
    END IF;

    PERFORM mc.service_request_link(pg_temp.fx('mc_a')::uuid, pg_temp.fx('mc_uuid_up'));
    BEGIN
        PERFORM mc.service_request_link(pg_temp.fx('mc_b')::uuid, pg_temp.fx('mc_uuid_up'));
        RAISE EXCEPTION 'fail: a live link request was taken over';
    EXCEPTION WHEN unique_violation THEN
        NULL;
    END;
    UPDATE mc.auth SET code_expires_at = now() - interval '1 minute' WHERE user_id = pg_temp.fx('mc_a')::uuid;
    PERFORM mc.service_request_link(pg_temp.fx('mc_b')::uuid, pg_temp.fx('mc_uuid_up'));
    IF (SELECT user_id FROM mc.auth WHERE mc_uuid = pg_temp.fx('mc_uuid_up')) <> pg_temp.fx('mc_b')::uuid THEN
        RAISE EXCEPTION 'fail: an expired request still held the Minecraft UUID';
    END IF;

    IF tracker.find_user_id_by_email(pg_temp.fx('email_unconfirmed')) IS NOT NULL THEN
        RAISE EXCEPTION 'fail: find_user_id_by_email matched an unconfirmed address';
    END IF;
    IF tracker.find_user_id_by_email(upper(pg_temp.fx('email_confirmed'))) IS DISTINCT FROM pg_temp.fx('confirmed')::uuid THEN
        RAISE EXCEPTION 'fail: find_user_id_by_email missed a confirmed address';
    END IF;

    IF jobboard.link_host_ok('github', 'https://evil.com\.github.com/x')
       OR jobboard.link_host_ok('github', 'https://evil.com@x.github.com/x') THEN
        RAISE EXCEPTION 'fail: a smuggled host passed as github';
    END IF;
    IF NOT jobboard.link_host_ok('github', 'https://gist.github.com/x')
       OR NOT jobboard.link_host_ok('website', 'https://example.com/') THEN
        RAISE EXCEPTION 'fail: an honest link was refused';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

CREATE OR REPLACE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__round3_fixture WHERE k = p_k $$;

DO $$
BEGIN
    PERFORM forum.service_record_moderation(pg_temp.fx('author')::uuid, 'thread_lock', 'thread', pg_temp.fx('thread_down'));

    PERFORM mc.service_request_link(pg_temp.fx('mc_a')::uuid, pg_temp.fx('mc_uuid_down'));
    UPDATE mc.auth SET code_expires_at = now() - interval '1 minute' WHERE user_id = pg_temp.fx('mc_a')::uuid;
    BEGIN
        PERFORM mc.service_request_link(pg_temp.fx('mc_c')::uuid, pg_temp.fx('mc_uuid_down'));
        RAISE EXCEPTION 'fail: down lets an expired request give way';
    EXCEPTION WHEN unique_violation THEN
        NULL;
    END;

    IF tracker.find_user_id_by_email(pg_temp.fx('email_unconfirmed')) IS DISTINCT FROM pg_temp.fx('unconfirmed')::uuid THEN
        RAISE EXCEPTION 'fail: down still skips unconfirmed addresses';
    END IF;

    IF NOT jobboard.link_host_ok('github', 'https://evil.com\.github.com/x') THEN
        RAISE EXCEPTION 'fail: down still refuses the backslash';
    END IF;
END;
$$;

DELETE FROM staff.members WHERE user_id = (SELECT v FROM public.__round3_fixture WHERE k = 'staff')::uuid;
DROP TABLE IF EXISTS public.__round3_fixture;

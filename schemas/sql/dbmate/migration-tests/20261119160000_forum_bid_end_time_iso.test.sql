-- Companion test fixtures for 20261119160000_forum_bid_end_time_iso.
-- Run via: ./test-migration.sh 20261119160000_forum_bid_end_time_iso
--
-- After up: a bid on an auction with an end time lands and leaves end_time in
-- ISO 8601. After down: the same bid fails the end_time CHECK again.

-- SEED
DROP TABLE IF EXISTS public.__forum_bid_fixture;
CREATE TABLE public.__forum_bid_fixture (
    role    TEXT PRIMARY KEY,
    user_id UUID,
    ref     TEXT
);
INSERT INTO public.__forum_bid_fixture (role, user_id) VALUES
    ('seller', gen_random_uuid()),
    ('bidder', gen_random_uuid());
INSERT INTO auth.users (id) SELECT user_id FROM public.__forum_bid_fixture;

INSERT INTO forum.spaces (slug, name) VALUES ('test-bid-end-time', 'Bid end time')
ON CONFLICT (slug) DO NOTHING;

WITH t AS (
    INSERT INTO forum.threads (title, body, author_id, space_id, thread_type, type_data)
    SELECT 'auction ' || n, 'body',
           (SELECT user_id FROM public.__forum_bid_fixture WHERE role = 'seller'),
           (SELECT id FROM forum.spaces WHERE slug = 'test-bid-end-time'),
           'auction',
           jsonb_build_object('currency', 'credits', 'end_time',
               to_char((now() + interval '1 day') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'))
      FROM generate_series(1, 2) n
    RETURNING id, title
)
INSERT INTO public.__forum_bid_fixture (role, ref)
SELECT CASE WHEN title = 'auction 1' THEN 'thread_up' ELSE 'thread_down' END, id FROM t;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_thread TEXT := (SELECT ref FROM public.__forum_bid_fixture WHERE role = 'thread_up');
    v_end    TEXT;
BEGIN
    PERFORM forum.service_place_bid(
        (SELECT user_id FROM public.__forum_bid_fixture WHERE role = 'bidder'),
        v_thread, 10, 'credits');
    SELECT type_data->>'end_time' INTO v_end FROM forum.threads WHERE id = v_thread;
    IF v_end !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$' THEN
        RAISE EXCEPTION 'fail: end_time not ISO 8601 after a bid (%)', v_end;
    END IF;
    IF (SELECT (type_data->>'current_bid')::BIGINT FROM forum.threads WHERE id = v_thread) <> 10 THEN
        RAISE EXCEPTION 'fail: the bid did not land';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    BEGIN
        PERFORM forum.service_place_bid(
            (SELECT user_id FROM public.__forum_bid_fixture WHERE role = 'bidder'),
            (SELECT ref FROM public.__forum_bid_fixture WHERE role = 'thread_down'),
            10, 'credits');
        RAISE EXCEPTION 'fail: down still writes a valid end_time';
    EXCEPTION WHEN check_violation THEN
        NULL;
    END;
END;
$$;

DROP TABLE IF EXISTS public.__forum_bid_fixture;

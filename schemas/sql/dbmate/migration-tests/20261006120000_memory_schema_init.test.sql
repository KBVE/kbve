-- Companion test fixtures for 20261006120000_memory_schema_init.
-- Run via: ./test-migration.sh 20261006120000_memory_schema_init
--
-- Vectors are one-hot over 2048 dimensions (a 1 at position k on a 0.01
-- floor), so the nearest neighbour of each is known without an embedding
-- provider.

-- SEED

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-0000000000a1'),
       ('b0000000-0000-4000-8000-0000000000a2')
ON CONFLICT (id) DO NOTHING;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    a      constant uuid := 'b0000000-0000-4000-8000-0000000000a1';
    b      constant uuid := 'b0000000-0000-4000-8000-0000000000a2';
    m      constant text := 'nvidia/llama-nemotron-embed-vl-1b-v2';
    v1     extensions.halfvec;
    v2     extensions.halfvec;
    v3     extensions.halfvec;
    id1    uuid;
    r      record;
    n      integer;
    t      timestamptz;
    plan   text := '';
    line   text;
BEGIN
    SELECT array_agg(CASE WHEN g = 1 THEN 1 ELSE 0.01 END)::real[]::extensions.halfvec INTO v1 FROM generate_series(1, 2048) g;
    SELECT array_agg(CASE WHEN g = 2 THEN 1 ELSE 0.01 END)::real[]::extensions.halfvec INTO v2 FROM generate_series(1, 2048) g;
    SELECT array_agg(CASE WHEN g = 3 THEN 1 ELSE 0.01 END)::real[]::extensions.halfvec INTO v3 FROM generate_series(1, 2048) g;

    -- The :free variant is stored as the bare model id, and recall by
    -- either spelling finds it.
    id1 := public.memory_remember(a, 'test', 'near one', v1, m || ':free');
    PERFORM public.memory_remember(a, 'test', 'near two', v2, m);
    PERFORM public.memory_remember(a, 'test', 'near three', v3, m);
    PERFORM public.memory_remember(b, 'test', 'someone else', v1, m);
    PERFORM public.memory_remember(a, 'test', 'other model', v1, 'other/model');
    INSERT INTO memory.entries (user_id, scope, content, embedding, model, created_at, expires_at)
    VALUES (a, 'test', 'expired', v1, m, now() - interval '2 hours', now() - interval '1 hour');

    IF (SELECT model FROM memory.entries WHERE id = id1) <> m THEN
        RAISE EXCEPTION 'fail: the :free variant was stored as part of the model id';
    END IF;

    SELECT * INTO r FROM public.memory_recall(a, 'test', v1, m || ':free', 8) LIMIT 1;
    IF r.id IS DISTINCT FROM id1 OR r.similarity < 0.99 THEN
        RAISE EXCEPTION 'fail: nearest to v1 was % (%), expected near one', r.content, r.similarity;
    END IF;

    SELECT count(*) INTO n FROM public.memory_recall(a, 'test', v1, m, 8);
    IF n <> 3 THEN
        RAISE EXCEPTION 'fail: recall returned % rows; another user, another model or an expired row leaked', n;
    END IF;

    SELECT count(*) INTO n FROM public.memory_recall(a, 'test', v1, m, NULL);
    IF n <> 3 THEN
        RAISE EXCEPTION 'fail: a NULL limit returned % rows, expected the default to cover all 3', n;
    END IF;

    SELECT count(*) INTO n FROM public.memory_recall(a, 'test', v1, m, 8, 0.99);
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: min similarity 0.99 returned % rows, expected only near one', n;
    END IF;

    SET LOCAL enable_seqscan = off;
    FOR line IN EXECUTE format(
        'EXPLAIN SELECT id FROM memory.entries ORDER BY embedding OPERATOR(extensions.<=>) %L::extensions.halfvec LIMIT 3', v2)
    LOOP
        plan := plan || line || E'\n';
    END LOOP;
    IF plan NOT LIKE '%entries_embedding_idx%' THEN
        RAISE EXCEPTION 'fail: nearest-neighbour query does not use the vchordrq index:%', E'\n' || plan;
    END IF;
    RESET enable_seqscan;

    -- Every argument a caller can get wrong raises 22023 before any statement.
    FOR line IN SELECT unnest(ARRAY[
        format('SELECT public.memory_remember(NULL, %L, %L, %L::extensions.halfvec, %L)', 'test', 'no owner', v1, m),
        format('SELECT public.memory_remember(%L, %L, %L, %L::extensions.halfvec, %L)', a, 'Bad Scope', 'x', v1, m),
        format('SELECT public.memory_remember(%L, %L, %L, %L::extensions.halfvec, %L, interval %L)', a, 'test', 'month', v1, m, '1 mon 1 day'),
        format('SELECT public.memory_remember(%L, %L, %L, %L::extensions.halfvec, %L, interval %L)', a, 'test', 'long', v1, m, '31 days'),
        format('SELECT public.memory_remember(%L, %L, %L, %L::extensions.halfvec, %L, NULL)', a, 'test', 'no ttl', v1, m),
        format('SELECT public.memory_remember(%L, %L, %L, %L::extensions.halfvec, %L, interval %L)', a, 'test', 'past', v1, m, '-1 hour'),
        format('SELECT public.memory_remember(%L, %L, %L, %L::extensions.halfvec, %L, interval %L, %L::jsonb)', a, 'test', 'array', v1, m, '1 hour', '[1]'),
        format('SELECT public.memory_remember(%L, %L, %L, array_fill(0::real, ARRAY[2048])::extensions.halfvec, %L)', a, 'test', 'zero', m),
        format('SELECT public.memory_remember(%L, %L, %L, array_fill(1e-25::real, ARRAY[2048])::extensions.vector::extensions.halfvec, %L)', a, 'test', 'tiny', m),
        format('SELECT public.memory_remember(%L, %L, %L, %L::extensions.halfvec, %L)', a, 'test', 'narrow', '[1,2,3]', m),
        format('SELECT public.memory_recall(NULL, %L, %L::extensions.halfvec, %L)', 'test', v1, m),
        format('SELECT public.memory_recall(%L, %L, %L::extensions.halfvec, %L)', a, 'test', '[1,2,3]', m),
        format('SELECT public.memory_recall(%L, %L, array_fill(0::real, ARRAY[2048])::extensions.halfvec, %L)', a, 'test', m),
        format('SELECT public.memory_recall(%L, %L, NULL, %L)', a, 'test', m),
        format('SELECT public.memory_recall(%L, %L, %L::extensions.halfvec, %L, 8, 1.5)', a, 'test', v1, m),
        format('SELECT public.memory_recall(%L, %L, %L::extensions.halfvec, %L, 8, %L::double precision)', a, 'test', v1, m, 'NaN'),
        format('SELECT public.memory_forget(NULL, %L)', 'test'),
        format('SELECT public.memory_touch(%L, %L, NULL)', a, id1)
    ]) LOOP
        BEGIN
            EXECUTE line;
            RAISE EXCEPTION 'fail: accepted: %', line;
        EXCEPTION WHEN invalid_parameter_value THEN NULL;
        END;
    END LOOP;

    t := public.memory_touch(a, id1, interval '48 hours');
    IF t IS NULL OR t < now() + interval '47 hours' THEN
        RAISE EXCEPTION 'fail: touch did not extend near one (got %)', t;
    END IF;
    IF public.memory_touch(a, id1, interval '1 hour') <> t THEN
        RAISE EXCEPTION 'fail: touching with a shorter ttl shortened the entry';
    END IF;
    -- An entry 29.5 days old touched for a day stops at its 30-day cap.
    UPDATE memory.entries SET created_at = now() - interval '29 days 12 hours', expires_at = now() + interval '1 hour'
     WHERE content = 'near three';
    t := public.memory_touch(a, (SELECT id FROM memory.entries WHERE content = 'near three'), interval '24 hours');
    IF t IS DISTINCT FROM (SELECT created_at + interval '30 days' FROM memory.entries WHERE content = 'near three') THEN
        RAISE EXCEPTION 'fail: touch near the cap gave %, expected the 30-day cap', t;
    END IF;

    -- Past five calls a plpgsql function's query switches to one generic
    -- plan for every caller; recall must stay right across that switch.
    FOR n IN 1..8 LOOP
        SELECT * INTO r FROM public.memory_recall(a, 'test', v2, m, 8) LIMIT 1;
        IF r.content <> 'near two' THEN
            RAISE EXCEPTION 'fail: call % of recall returned %, expected near two', n, r.content;
        END IF;
        IF (SELECT count(*) FROM public.memory_recall(b, 'test', v2, m, 8)) <> 1 THEN
            RAISE EXCEPTION 'fail: call % of recall for user b leaked rows', n;
        END IF;
    END LOOP;

    IF public.memory_touch(b, id1, interval '48 hours') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: user b extended user a''s memory';
    END IF;

    SET LOCAL ROLE authenticated;
    BEGIN
        PERFORM count(*) FROM memory.entries;
        RAISE EXCEPTION 'fail: authenticated can read memory.entries';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    RESET ROLE;

    SET LOCAL ROLE service_role;
    BEGIN
        INSERT INTO memory.entries (user_id, scope, content, embedding, model, created_at, expires_at)
        VALUES (a, 'test', 'forever', v1, m, '2999-01-01', '2999-01-30');
        RAISE EXCEPTION 'fail: service_role inserted directly, past the expiry rules';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    RESET ROLE;

    IF public.memory_forget(a, 'test') <> 5 THEN
        RAISE EXCEPTION 'fail: forget did not delete user a''s 5 rows';
    END IF;
    IF public.memory_forget(b, 'test') <> 1 THEN
        RAISE EXCEPTION 'fail: forget did not delete user b''s row';
    END IF;

    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        EXECUTE 'SELECT count(*) FROM cron.job WHERE jobname = $1' INTO n USING 'memory-entries-expire';
        IF n <> 1 THEN
            RAISE EXCEPTION 'fail: memory-entries-expire is not scheduled';
        END IF;
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    n integer := 0;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'memory') THEN
        RAISE EXCEPTION 'fail: memory schema survived rollback';
    END IF;
    IF to_regprocedure('public.memory_forget(uuid, text)') IS NOT NULL
       OR to_regprocedure('public.memory_touch(uuid, uuid, interval)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: memory RPCs survived rollback';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        EXECUTE 'SELECT count(*) FROM cron.job WHERE jobname = $1' INTO n USING 'memory-entries-expire';
    END IF;
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: memory-entries-expire survived rollback';
    END IF;
END;
$$;

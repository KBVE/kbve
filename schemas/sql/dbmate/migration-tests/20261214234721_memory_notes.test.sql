-- Companion test fixtures for 20261214234721_memory_notes.
-- Run via: ./test-migration.sh 20261214234721_memory_notes
--
-- The claims under test: a note has no expiry; saving the same text again
-- returns the same note; recall returns the nearest live notes within the
-- character budget, the first whatever its length, and counts each one;
-- another owner, scope or model sees nothing; a superseded note is hidden,
-- a chain cannot point back at a superseded note, and saving its text again
-- brings it back; forget removes one note, the notes it superseded, or a
-- scope; bad arguments raise
-- 22023; only service_role may call the functions. After down the table and
-- functions are gone and memory.entries is untouched.

-- SEED

INSERT INTO auth.users (id)
VALUES ('c0000000-0000-4000-8000-0000000005a1'),
       ('c0000000-0000-4000-8000-0000000005a2')
ON CONFLICT (id) DO NOTHING;

-- ASSERT_AFTER_UP

CREATE OR REPLACE FUNCTION pg_temp.unit(p_dim integer, p_tilt double precision DEFAULT 0)
RETURNS extensions.halfvec
LANGUAGE sql
AS $$
    SELECT ('[' || string_agg(
                CASE WHEN i = p_dim THEN '1'
                     WHEN i = 2048 THEN p_tilt::text
                     ELSE '0' END, ',' ORDER BY i) || ']')::extensions.halfvec
      FROM generate_series(1, 2048) AS i;
$$;

DO $$
DECLARE
    ann  constant uuid := 'c0000000-0000-4000-8000-0000000005a1';
    bob  constant uuid := 'c0000000-0000-4000-8000-0000000005a2';
    s    constant text := 'repo:kbve/workspace';
    m    constant text := 'test/embed-2048';
    a uuid; a2 uuid; b uuid; c uuid; d uuid;
    ids uuid[];
    n integer;
BEGIN
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'memory' AND table_name = 'notes'
                  AND column_name = 'expires_at') THEN
        RAISE EXCEPTION 'notes must not expire';
    END IF;

    a  := public.memory_note(ann, s, 'clippy runs with -D warnings', pg_temp.unit(1), m);
    a2 := public.memory_note(ann, s, 'clippy runs with -D warnings', pg_temp.unit(1), m || ':free', '{"v":2}');
    IF a IS DISTINCT FROM a2 THEN
        RAISE EXCEPTION 'saving the same text twice made two notes';
    END IF;
    IF (SELECT count(*) FROM memory.notes WHERE user_id = ann) <> 1
       OR (SELECT metadata->>'v' FROM memory.notes WHERE id = a) <> '2' THEN
        RAISE EXCEPTION 'a repeated save should update the one note';
    END IF;

    b := public.memory_note(ann, s, repeat('b', 900), pg_temp.unit(1, 0.2), m);
    c := public.memory_note(ann, s, repeat('c', 900), pg_temp.unit(1, 0.4), m);
    d := public.memory_note(ann, s, repeat('d', 1900), pg_temp.unit(2), m);

    SELECT array_agg(r.id ORDER BY r.similarity DESC)
      INTO ids
      FROM public.memory_note_recall(ann, s, pg_temp.unit(1), m, 5, 1000) AS r;
    IF ids IS DISTINCT FROM ARRAY[a, b] THEN
        RAISE EXCEPTION 'recall within 1000 chars should be [a, b], got %', ids;
    END IF;
    IF (SELECT recall_count FROM memory.notes WHERE id = a) <> 1
       OR (SELECT recall_count FROM memory.notes WHERE id = c) <> 0
       OR (SELECT recall_count FROM memory.notes WHERE id = d) <> 0
       OR (SELECT last_recalled_at FROM memory.notes WHERE id = b) IS NULL THEN
        RAISE EXCEPTION 'recall should count exactly the notes it returned';
    END IF;

    SELECT count(*) INTO n FROM public.memory_note_recall(ann, s, pg_temp.unit(2), m, 5, 10);
    IF n <> 1 THEN
        RAISE EXCEPTION 'the first note comes back whatever its length, got % rows', n;
    END IF;

    SELECT count(*) INTO n FROM public.memory_note_recall(bob, s, pg_temp.unit(1), m);
    IF n <> 0 THEN RAISE EXCEPTION 'another owner saw % notes', n; END IF;
    SELECT count(*) INTO n FROM public.memory_note_recall(ann, 'repo:other', pg_temp.unit(1), m);
    IF n <> 0 THEN RAISE EXCEPTION 'another scope saw % notes', n; END IF;
    SELECT count(*) INTO n FROM public.memory_note_recall(ann, s, pg_temp.unit(1), 'other/model');
    IF n <> 0 THEN RAISE EXCEPTION 'another model saw % notes', n; END IF;

    IF NOT public.memory_note_supersede(ann, b, c) THEN
        RAISE EXCEPTION 'ann should be able to supersede b with c';
    END IF;
    IF EXISTS (SELECT 1 FROM public.memory_note_recall(ann, s, pg_temp.unit(1), m, 20, 100000) AS r
                WHERE r.id = b) THEN
        RAISE EXCEPTION 'a superseded note was recalled';
    END IF;
    IF public.memory_note_supersede(ann, c, b) THEN
        RAISE EXCEPTION 'a note was superseded by one already superseded';
    END IF;
    IF public.memory_note_supersede(bob, a, c) THEN
        RAISE EXCEPTION 'bob superseded ann''s note';
    END IF;
    PERFORM public.memory_note(ann, s, repeat('b', 900), pg_temp.unit(1, 0.2), m);
    IF (SELECT superseded_by FROM memory.notes WHERE id = b) IS NOT NULL THEN
        RAISE EXCEPTION 'saving a superseded text again should bring it back';
    END IF;

    BEGIN
        PERFORM public.memory_note(ann, s, repeat('x', 2001), pg_temp.unit(1), m);
        RAISE EXCEPTION 'a 2001-character note was accepted';
    EXCEPTION WHEN invalid_parameter_value THEN NULL;
    END;
    BEGIN
        PERFORM public.memory_note(ann, 'Bad Scope', 'x', pg_temp.unit(1), m);
        RAISE EXCEPTION 'a bad scope was accepted';
    EXCEPTION WHEN invalid_parameter_value THEN NULL;
    END;
    BEGIN
        PERFORM public.memory_note_supersede(ann, a, a);
        RAISE EXCEPTION 'a note superseded itself';
    EXCEPTION WHEN invalid_parameter_value THEN NULL;
    END;

    IF public.memory_note_forget(ann, s, d) <> 1 THEN
        RAISE EXCEPTION 'forget by id should delete one note';
    END IF;

    IF NOT public.memory_note_supersede(ann, b, c) THEN
        RAISE EXCEPTION 'b should be supersedable by c again';
    END IF;
    PERFORM public.memory_note_forget(ann, s, c);
    IF EXISTS (SELECT 1 FROM memory.notes WHERE id IN (b, c)) THEN
        RAISE EXCEPTION 'forgetting a note should forget what it superseded';
    END IF;
    IF public.memory_note_forget(ann, s) <> 1 THEN
        RAISE EXCEPTION 'forget by scope should delete the remaining note';
    END IF;

    IF has_function_privilege('authenticated', 'public.memory_note(uuid, text, text, extensions.halfvec, text, jsonb)', 'EXECUTE')
       OR has_function_privilege('anon', 'public.memory_note_forget(uuid, text, uuid)', 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'public.memory_note_recall(uuid, text, extensions.halfvec, text, integer, integer, double precision)', 'EXECUTE') THEN
        RAISE EXCEPTION 'memory_note functions should be service_role only';
    END IF;

    RAISE NOTICE 'memory_notes: all claims hold.';
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regclass('memory.notes') IS NOT NULL THEN
        RAISE EXCEPTION 'memory.notes survived down';
    END IF;
    IF to_regprocedure('public.memory_note(uuid, text, text, extensions.halfvec, text, jsonb)') IS NOT NULL THEN
        RAISE EXCEPTION 'memory_note survived down';
    END IF;
    IF to_regclass('memory.entries') IS NULL THEN
        RAISE EXCEPTION 'down took memory.entries with it';
    END IF;
END;
$$;

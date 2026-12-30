-- migrate:up

-- ============================================================
-- MEMORY NOTES — what agents learn, kept until replaced or removed
--
-- memory.entries expires within 30 days by design. A note does not: it is
-- a finding an agent should not have to pay to learn again. What keeps
-- recall cheap instead of a timer: one row per distinct text, a newer note
-- that supersedes an older one hides it, notes are short, and recall
-- returns a few within a character budget. last_recalled_at and
-- recall_count say which notes earn their place, for a later prune that
-- is someone's decision rather than a schedule.
--
-- Same rules as memory.entries: every row has an owner, the caller embeds,
-- and nothing reads or writes except through the functions below.
-- ============================================================

CREATE TABLE IF NOT EXISTS memory.notes (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id          uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    scope            text        NOT NULL,
    content          text        NOT NULL,
    content_hash     text        GENERATED ALWAYS AS (md5(content)) STORED,
    embedding        extensions.halfvec(2048) NOT NULL,
    model            text        NOT NULL,
    metadata         jsonb       NOT NULL DEFAULT '{}'::jsonb,
    superseded_by    uuid        REFERENCES memory.notes (id) ON DELETE CASCADE,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    last_recalled_at timestamptz,
    recall_count     integer     NOT NULL DEFAULT 0,
    CONSTRAINT notes_scope_shape    CHECK (scope ~ '^[a-z0-9][a-z0-9_.:/-]{0,127}$'),
    CONSTRAINT notes_content_length CHECK (length(content) BETWEEN 1 AND 2000),
    CONSTRAINT notes_model_shape    CHECK (model ~ '^[A-Za-z0-9][A-Za-z0-9_./-]{0,199}$'),
    CONSTRAINT notes_metadata_shape CHECK (jsonb_typeof(metadata) = 'object' AND pg_column_size(metadata) <= 4096),
    CONSTRAINT notes_embedding_norm CHECK (extensions.l2_norm(embedding) > 0.001),
    CONSTRAINT notes_not_self       CHECK (superseded_by IS DISTINCT FROM id)
);

COMMENT ON TABLE memory.notes IS
    'Durable agent memory, one owner per row. No expiry: a note leaves when superseded or forgotten. Written only through the memory_note* functions.';

CREATE UNIQUE INDEX IF NOT EXISTS notes_text_uq
    ON memory.notes (user_id, scope, content_hash);

CREATE INDEX IF NOT EXISTS notes_embedding_idx
    ON memory.notes USING vchordrq (embedding extensions.halfvec_cosine_ops);

CREATE INDEX IF NOT EXISTS notes_owner_idx
    ON memory.notes (user_id, scope, model)
    WHERE superseded_by IS NULL;

ALTER TABLE memory.notes ENABLE ROW LEVEL SECURITY;

REVOKE ALL ON TABLE memory.notes FROM PUBLIC, anon, authenticated, service_role;
GRANT SELECT, DELETE ON memory.notes TO service_role;

-- ===========================================
-- RPCS — service_role only. p_user_id is the id the calling service
-- verified, never one from the request body.
-- ===========================================

-- Saving text the scope already holds updates that note rather than adding
-- one, and brings it back if it had been superseded. Forgetting a note also
-- forgets the notes it superseded.
CREATE OR REPLACE FUNCTION public.memory_note(
    p_user_id   uuid,
    p_scope     text,
    p_content   text,
    p_embedding extensions.halfvec,
    p_model     text,
    p_metadata  jsonb DEFAULT '{}'::jsonb
)
RETURNS uuid
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_model text := split_part(p_model, ':', 1);
    v_id    uuid;
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user id is required' USING ERRCODE = '22023';
    END IF;
    IF p_scope IS NULL OR p_scope !~ '^[a-z0-9][a-z0-9_.:/-]{0,127}$' THEN
        RAISE EXCEPTION 'scope must match ^[a-z0-9][a-z0-9_.:/-]{0,127}$' USING ERRCODE = '22023';
    END IF;
    IF p_content IS NULL OR length(p_content) NOT BETWEEN 1 AND 2000 THEN
        RAISE EXCEPTION 'a note must be 1 to 2000 characters' USING ERRCODE = '22023';
    END IF;
    IF v_model IS NULL OR v_model !~ '^[A-Za-z0-9][A-Za-z0-9_./-]{0,199}$' THEN
        RAISE EXCEPTION 'model must be an embedding model id' USING ERRCODE = '22023';
    END IF;
    IF p_embedding IS NULL OR extensions.vector_dims(p_embedding) <> 2048 THEN
        RAISE EXCEPTION 'embedding must have 2048 dimensions' USING ERRCODE = '22023';
    END IF;
    IF extensions.l2_norm(p_embedding) <= 0.001 THEN
        RAISE EXCEPTION 'embedding must be nonzero for cosine search' USING ERRCODE = '22023';
    END IF;
    IF p_metadata IS NOT NULL
       AND (jsonb_typeof(p_metadata) <> 'object' OR pg_column_size(p_metadata) > 4096) THEN
        RAISE EXCEPTION 'metadata must be a JSON object of at most 4 KiB' USING ERRCODE = '22023';
    END IF;

    INSERT INTO memory.notes AS n (user_id, scope, content, embedding, model, metadata)
    VALUES (p_user_id, p_scope, p_content, p_embedding, v_model, coalesce(p_metadata, '{}'::jsonb))
    ON CONFLICT (user_id, scope, content_hash) DO UPDATE
       SET content       = excluded.content,
           embedding     = excluded.embedding,
           model         = excluded.model,
           metadata      = excluded.metadata,
           superseded_by = NULL,
           updated_at    = now()
    RETURNING n.id INTO v_id;
    RETURN v_id;
END;
$$;

-- The nearest live notes, kept to p_max_chars of content in all; the first
-- is always returned whatever its length. Each note returned is counted, so
-- recall writes: call it with POST on the primary, never a read-only replica.
CREATE OR REPLACE FUNCTION public.memory_note_recall(
    p_user_id        uuid,
    p_scope          text,
    p_embedding      extensions.halfvec,
    p_model          text,
    p_limit          integer DEFAULT 5,
    p_max_chars      integer DEFAULT 2000,
    p_min_similarity double precision DEFAULT NULL
)
RETURNS TABLE (
    id         uuid,
    content    text,
    metadata   jsonb,
    similarity double precision,
    created_at timestamptz
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET vchordrq.prefilter = on
AS $$
DECLARE
    v_model text := split_part(p_model, ':', 1);
BEGIN
    IF p_user_id IS NULL OR p_scope IS NULL OR v_model IS NULL OR v_model = '' THEN
        RAISE EXCEPTION 'user id, scope and model are required' USING ERRCODE = '22023';
    END IF;
    IF p_embedding IS NULL OR extensions.vector_dims(p_embedding) <> 2048 THEN
        RAISE EXCEPTION 'embedding must have 2048 dimensions' USING ERRCODE = '22023';
    END IF;
    IF extensions.l2_norm(p_embedding) <= 0.001 THEN
        RAISE EXCEPTION 'embedding must be nonzero for cosine search' USING ERRCODE = '22023';
    END IF;
    IF p_min_similarity IS NOT NULL AND NOT (p_min_similarity BETWEEN -1.0 AND 1.0) THEN
        RAISE EXCEPTION 'minimum similarity must be between -1 and 1' USING ERRCODE = '22023';
    END IF;

    RETURN QUERY
    WITH top AS (
        SELECT n.id, n.content, n.metadata,
               1 - (n.embedding OPERATOR(extensions.<=>) p_embedding) AS similarity,
               n.created_at
          FROM memory.notes AS n
         WHERE n.user_id = p_user_id
           AND n.scope = p_scope
           AND n.model = v_model
           AND n.superseded_by IS NULL
         ORDER BY n.embedding OPERATOR(extensions.<=>) p_embedding
         LIMIT least(greatest(coalesce(p_limit, 5), 1), 20)
    ), ranked AS (
        SELECT t.*,
               row_number() OVER w AS rn,
               sum(length(t.content)) OVER w AS running
          FROM top AS t
         WHERE p_min_similarity IS NULL OR t.similarity >= p_min_similarity
        WINDOW w AS (ORDER BY t.similarity DESC, t.id ROWS UNBOUNDED PRECEDING)
    ), chosen AS (
        SELECT r.id, r.content, r.metadata, r.similarity, r.created_at
          FROM ranked AS r
         WHERE r.rn = 1 OR r.running <= greatest(coalesce(p_max_chars, 2000), 1)
    ), counted AS (
        -- SKIP LOCKED: recall never waits, so it cannot deadlock; a note
        -- locked by anyone is returned uncounted.
        UPDATE memory.notes AS n
           SET last_recalled_at = now(),
               recall_count     = n.recall_count + 1
         WHERE n.id IN (
               SELECT l.id FROM memory.notes AS l
                WHERE l.id IN (SELECT c.id FROM chosen AS c)
                  FOR NO KEY UPDATE SKIP LOCKED)
    )
    SELECT c.id, c.content, c.metadata, c.similarity, c.created_at
      FROM chosen AS c
     ORDER BY c.similarity DESC, c.id;
END;
$$;

-- Marks p_old as replaced by p_new. Both must be the caller's, in one
-- scope, and p_new must itself be live, so a chain only points forward.
CREATE OR REPLACE FUNCTION public.memory_note_supersede(
    p_user_id uuid,
    p_old     uuid,
    p_new     uuid
)
RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_n integer;
BEGIN
    IF p_user_id IS NULL OR p_old IS NULL OR p_new IS NULL THEN
        RAISE EXCEPTION 'user id and both note ids are required' USING ERRCODE = '22023';
    END IF;
    IF p_old = p_new THEN
        RAISE EXCEPTION 'a note cannot supersede itself' USING ERRCODE = '22023';
    END IF;

    -- Both rows locked in id order, so two opposite supersedes cannot each see
    -- the other live and commit a cycle.
    PERFORM 1 FROM memory.notes AS l
      WHERE l.id IN (p_old, p_new)
        AND l.user_id = p_user_id
      ORDER BY l.id
        FOR UPDATE;

    UPDATE memory.notes AS o
       SET superseded_by = p_new,
           updated_at    = now()
      FROM memory.notes AS n
     WHERE o.id = p_old
       AND o.user_id = p_user_id
       AND n.id = p_new
       AND n.user_id = p_user_id
       AND n.scope = o.scope
       AND n.superseded_by IS NULL;
    GET DIAGNOSTICS v_n = ROW_COUNT;
    RETURN v_n = 1;
END;
$$;

-- Deletes one note, or with p_id NULL every note of the user in the scope.
CREATE OR REPLACE FUNCTION public.memory_note_forget(
    p_user_id uuid,
    p_scope   text,
    p_id      uuid DEFAULT NULL
)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_n integer;
BEGIN
    IF p_user_id IS NULL OR p_scope IS NULL THEN
        RAISE EXCEPTION 'user id and scope are required' USING ERRCODE = '22023';
    END IF;

    -- One statement locks the scope's rows in id order, as supersede does, and
    -- deletes only those.
    DELETE FROM memory.notes AS n
     WHERE n.id IN (
           SELECT l.id FROM memory.notes AS l
            WHERE l.user_id = p_user_id
              AND l.scope = p_scope
            ORDER BY l.id
              FOR UPDATE)
       AND (p_id IS NULL OR n.id = p_id);
    GET DIAGNOSTICS v_n = ROW_COUNT;
    RETURN v_n;
END;
$$;

ALTER FUNCTION public.memory_note(uuid, text, text, extensions.halfvec, text, jsonb) OWNER TO postgres;
ALTER FUNCTION public.memory_note_recall(uuid, text, extensions.halfvec, text, integer, integer, double precision) OWNER TO postgres;
ALTER FUNCTION public.memory_note_supersede(uuid, uuid, uuid) OWNER TO postgres;
ALTER FUNCTION public.memory_note_forget(uuid, text, uuid) OWNER TO postgres;

REVOKE ALL ON FUNCTION public.memory_note(uuid, text, text, extensions.halfvec, text, jsonb) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.memory_note_recall(uuid, text, extensions.halfvec, text, integer, integer, double precision) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.memory_note_supersede(uuid, uuid, uuid) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.memory_note_forget(uuid, text, uuid) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.memory_note(uuid, text, text, extensions.halfvec, text, jsonb) TO service_role;
GRANT EXECUTE ON FUNCTION public.memory_note_recall(uuid, text, extensions.halfvec, text, integer, integer, double precision) TO service_role;
GRANT EXECUTE ON FUNCTION public.memory_note_supersede(uuid, uuid, uuid) TO service_role;
GRANT EXECUTE ON FUNCTION public.memory_note_forget(uuid, text, uuid) TO service_role;

DO $$
BEGIN
    IF has_table_privilege('authenticated', 'memory.notes', 'SELECT')
       OR has_table_privilege('anon', 'memory.notes', 'SELECT')
       OR has_table_privilege('service_role', 'memory.notes', 'INSERT')
       OR has_table_privilege('service_role', 'memory.notes', 'UPDATE') THEN
        RAISE EXCEPTION 'memory.notes table grants are wider than intended';
    END IF;
    IF EXISTS (
        SELECT 1
          FROM unnest(ARRAY[
                   'public.memory_note(uuid, text, text, extensions.halfvec, text, jsonb)',
                   'public.memory_note_recall(uuid, text, extensions.halfvec, text, integer, integer, double precision)',
                   'public.memory_note_supersede(uuid, uuid, uuid)',
                   'public.memory_note_forget(uuid, text, uuid)']) AS f(sig),
               unnest(ARRAY['anon', 'authenticated']) AS r(role)
         WHERE has_function_privilege(r.role, f.sig, 'EXECUTE')
    ) THEN
        RAISE EXCEPTION 'memory_note functions are executable beyond service_role';
    END IF;
    RAISE NOTICE 'memory_notes: table, indexes, grants and RPCs verified.';
END;
$$ LANGUAGE plpgsql;

-- migrate:down

DROP FUNCTION IF EXISTS public.memory_note_forget(uuid, text, uuid);
DROP FUNCTION IF EXISTS public.memory_note_supersede(uuid, uuid, uuid);
DROP FUNCTION IF EXISTS public.memory_note_recall(uuid, text, extensions.halfvec, text, integer, integer, double precision);
DROP FUNCTION IF EXISTS public.memory_note(uuid, text, text, extensions.halfvec, text, jsonb);
DROP TABLE IF EXISTS memory.notes;

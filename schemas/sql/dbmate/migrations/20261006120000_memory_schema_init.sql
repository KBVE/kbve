-- migrate:up

-- ============================================================
-- MEMORY SCHEMA — short-term semantic memory
--
-- Each row is a user's piece of text and its embedding, and expires:
-- pg_cron deletes it once expires_at passes. The database never calls
-- an embedding provider. The caller embeds (an internal key today, a
-- user's own key later) and hands the vector in, so no provider key is
-- ever stored or seen here.
--
-- Every row belongs to a user. Staff have accounts and use their own;
-- system-level memory, if it comes, is a different table rather than a
-- NULL owner here, so a service that loses the user id fails instead of
-- writing into memory everyone shares.
--
-- The column is halfvec(2048), the width of
-- nvidia/llama-nemotron-embed-vl-1b-v2. pgvector's hnsw would index it
-- (halfvec goes to 4000 dimensions), but the index is VectorChord's
-- vchordrq: it prefilters by owner, which keeps recall for a user with
-- few rows from walking the whole index, and it keeps a RaBitQ code per
-- row to find candidates and reranks them against this column. halfvec
-- halves the storage of vector and left the top 8 unchanged in testing;
-- a rabitq8 column would halve it again, but discards the vector the
-- index reranks against. Distances are only comparable within one
-- model, so every row records the model that made it and recall only
-- matches rows from the same one.
--
-- Depends on: vchord in shared_preload_libraries (kilobase image
--             17.6.1.178-1, kube/kilobase/manifests/postgres-cluster.yaml)
-- ============================================================

CREATE EXTENSION IF NOT EXISTS vchord WITH SCHEMA extensions CASCADE;

CREATE SCHEMA IF NOT EXISTS memory;

-- ===========================================
-- TABLE
-- ===========================================

CREATE TABLE IF NOT EXISTS memory.entries (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    scope       text        NOT NULL,
    content     text        NOT NULL,
    embedding   extensions.halfvec(2048) NOT NULL,
    model       text        NOT NULL,
    metadata    jsonb       NOT NULL DEFAULT '{}'::jsonb,
    created_at  timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz NOT NULL DEFAULT now() + interval '24 hours',
    CONSTRAINT entries_scope_shape    CHECK (scope ~ '^[a-z0-9][a-z0-9_.:-]{0,127}$'),
    CONSTRAINT entries_content_length CHECK (length(content) BETWEEN 1 AND 32768),
    CONSTRAINT entries_model_shape    CHECK (model ~ '^[A-Za-z0-9][A-Za-z0-9_./-]{0,199}$'),
    CONSTRAINT entries_metadata_shape CHECK (jsonb_typeof(metadata) = 'object' AND pg_column_size(metadata) <= 16384),
    -- A zero or vanishing vector has no cosine distance; real embeddings
    -- are unit length.
    CONSTRAINT entries_embedding_norm CHECK (extensions.l2_norm(embedding) > 0.001),
    CONSTRAINT entries_expiry_window  CHECK (expires_at > created_at AND expires_at <= created_at + interval '30 days')
);

COMMENT ON TABLE memory.entries IS
    'Short-term semantic memory, one owner per row. scope names the service or session; embedded by the caller; deleted by pg_cron once expires_at passes. Written only through the memory_* functions.';

-- Default build options: one list, every query scans every RaBitQ code.
-- Right for thousands of rows. Past about 100k, rebuild with
-- options = 'residual_quantization = true
--            [build.internal]
--            lists = [1000]
--            spherical_centroids = true'
-- and in the same change ALTER FUNCTION public.memory_recall SET
-- vchordrq.probes to match, or every scan errors. With rows turning over
-- daily the centroids go stale, so that also wants a periodic
-- REINDEX CONCURRENTLY.
CREATE INDEX IF NOT EXISTS entries_embedding_idx
    ON memory.entries USING vchordrq (embedding extensions.halfvec_cosine_ops);

CREATE INDEX IF NOT EXISTS entries_owner_idx
    ON memory.entries (user_id, scope, model);

CREATE INDEX IF NOT EXISTS entries_expires_idx
    ON memory.entries (expires_at);

-- ===========================================
-- RLS + GRANTS
--
-- No policies: nothing reads this table except through the functions
-- below and service_role, which bypasses RLS. No INSERT or UPDATE for
-- service_role either, since those would let it set created_at and
-- expires_at past the expiry rules; it may read and delete.
-- ===========================================

ALTER TABLE memory.entries ENABLE ROW LEVEL SECURITY;

-- Grants add to whatever default privileges handed out at CREATE, so clear
-- them first rather than rely on there being none.
REVOKE ALL ON SCHEMA memory FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON TABLE memory.entries FROM PUBLIC, anon, authenticated, service_role;

GRANT USAGE ON SCHEMA memory TO service_role;
GRANT SELECT, DELETE ON memory.entries TO service_role;

-- ===========================================
-- RPCS — service_role only
--
-- p_user_id is taken as given: the calling service must pass the id it
-- verified from the request's JWT, never one from the request body. The
-- definers run as postgres, a superuser, which RLS does not bind.
--
-- Arguments are checked here, before any statement, and raise 22023. The
-- table's CHECKs stay as the backstop, but their failure DETAIL echoes the
-- whole row, content included, to the caller and the server log.
--
-- model names one embedding recipe -- weights, revision, pooling,
-- normalization, any instruction prefix -- not just a model family; a
-- caller that changes any of those must use a new id, or recall compares
-- vectors from different spaces. The OpenRouter variant (`:free`,
-- `:nitro`, ...) is dropped because it picks an endpoint for the same
-- recipe, so moving from the free endpoint to the paid one keeps the same
-- vectors.
-- ===========================================

CREATE OR REPLACE FUNCTION public.memory_remember(
    p_user_id   uuid,
    p_scope     text,
    p_content   text,
    p_embedding extensions.halfvec,
    p_model     text,
    p_ttl       interval DEFAULT interval '24 hours',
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
    IF p_scope IS NULL OR p_scope !~ '^[a-z0-9][a-z0-9_.:-]{0,127}$' THEN
        RAISE EXCEPTION 'scope must match ^[a-z0-9][a-z0-9_.:-]{0,127}$' USING ERRCODE = '22023';
    END IF;
    IF p_content IS NULL OR length(p_content) NOT BETWEEN 1 AND 32768 THEN
        RAISE EXCEPTION 'content must be 1 to 32768 characters' USING ERRCODE = '22023';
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
    -- Measured from now, not compared as intervals: '1 mon' is not more
    -- than '30 days' as an interval, but from today it can be 31 days.
    IF p_ttl IS NULL OR now() + p_ttl <= now() OR now() + p_ttl > now() + interval '30 days' THEN
        RAISE EXCEPTION 'ttl must be positive and at most 30 days' USING ERRCODE = '22023';
    END IF;
    IF p_metadata IS NOT NULL
       AND (jsonb_typeof(p_metadata) <> 'object' OR pg_column_size(p_metadata) > 16384) THEN
        RAISE EXCEPTION 'metadata must be a JSON object of at most 16 KiB' USING ERRCODE = '22023';
    END IF;

    INSERT INTO memory.entries (user_id, scope, content, embedding, model, metadata, expires_at)
    VALUES (p_user_id, p_scope, p_content, p_embedding, v_model,
            coalesce(p_metadata, '{}'::jsonb), now() + p_ttl)
    RETURNING id INTO v_id;
    RETURN v_id;
END;
$$;

-- Prefiltering applies the owner, scope and model conditions to RaBitQ
-- candidates before reranking them. Without it, recall for a user with
-- few rows walked and reranked the whole index under the generic plan a
-- pooled connection settles on: about 250 ms at 20k rows, against 10 ms.
-- The similarity floor is applied to the top results rather than inside
-- the scan, where a high floor made the scan read everything.
CREATE OR REPLACE FUNCTION public.memory_recall(
    p_user_id        uuid,
    p_scope          text,
    p_embedding      extensions.halfvec,
    p_model          text,
    p_limit          integer DEFAULT 8,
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
STABLE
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
    -- NOT BETWEEN also rejects NaN and the infinities.
    IF p_min_similarity IS NOT NULL AND NOT (p_min_similarity BETWEEN -1.0 AND 1.0) THEN
        RAISE EXCEPTION 'minimum similarity must be between -1 and 1' USING ERRCODE = '22023';
    END IF;

    -- An explicit NULL limit skips the DEFAULT, and greatest() ignores
    -- NULLs, so without coalesce it would come out as 1.
    RETURN QUERY
    SELECT top.id, top.content, top.metadata, top.similarity, top.created_at
      FROM (
        SELECT e.id, e.content, e.metadata,
               1 - (e.embedding OPERATOR(extensions.<=>) p_embedding) AS similarity,
               e.created_at
          FROM memory.entries AS e
         WHERE e.user_id = p_user_id
           AND e.scope = p_scope
           AND e.model = v_model
           AND e.expires_at > now()
         ORDER BY e.embedding OPERATOR(extensions.<=>) p_embedding
         LIMIT least(greatest(coalesce(p_limit, 8), 1), 100)
      ) AS top
     WHERE p_min_similarity IS NULL OR top.similarity >= p_min_similarity
     ORDER BY top.similarity DESC;
END;
$$;

-- Touch only ever extends: an entry with a week left keeps its week when
-- touched with a day. The lifetime cap is from creation, so a memory can be
-- kept alive up to 30 days after it was made, not renewed indefinitely;
-- near the cap a touch extends to the cap rather than failing, and the
-- returned expiry says where it landed.
CREATE OR REPLACE FUNCTION public.memory_touch(
    p_user_id uuid,
    p_id      uuid,
    p_ttl     interval DEFAULT interval '24 hours'
)
RETURNS timestamptz
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_created timestamptz;
    v_expires timestamptz;
BEGIN
    IF p_user_id IS NULL OR p_id IS NULL THEN
        RAISE EXCEPTION 'user id and entry id are required' USING ERRCODE = '22023';
    END IF;
    IF p_ttl IS NULL OR now() + p_ttl <= now() THEN
        RAISE EXCEPTION 'ttl must be positive' USING ERRCODE = '22023';
    END IF;

    SELECT e.created_at INTO v_created
      FROM memory.entries AS e
     WHERE e.id = p_id AND e.user_id = p_user_id AND e.expires_at > now()
       FOR UPDATE;
    IF NOT FOUND THEN
        RETURN NULL;
    END IF;
    UPDATE memory.entries AS e
       SET expires_at = greatest(e.expires_at, least(now() + p_ttl, v_created + interval '30 days'))
     WHERE e.id = p_id
    RETURNING e.expires_at INTO v_expires;
    RETURN v_expires;
END;
$$;

CREATE OR REPLACE FUNCTION public.memory_forget(
    p_user_id uuid,
    p_scope   text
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

    DELETE FROM memory.entries
     WHERE user_id = p_user_id
       AND scope = p_scope;
    GET DIAGNOSTICS v_n = ROW_COUNT;
    RETURN v_n;
END;
$$;

ALTER FUNCTION public.memory_remember(uuid, text, text, extensions.halfvec, text, interval, jsonb) OWNER TO postgres;
ALTER FUNCTION public.memory_recall(uuid, text, extensions.halfvec, text, integer, double precision) OWNER TO postgres;
ALTER FUNCTION public.memory_touch(uuid, uuid, interval) OWNER TO postgres;
ALTER FUNCTION public.memory_forget(uuid, text) OWNER TO postgres;

REVOKE ALL ON FUNCTION public.memory_remember(uuid, text, text, extensions.halfvec, text, interval, jsonb) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.memory_recall(uuid, text, extensions.halfvec, text, integer, double precision) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.memory_touch(uuid, uuid, interval) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.memory_forget(uuid, text) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.memory_remember(uuid, text, text, extensions.halfvec, text, interval, jsonb) TO service_role;
GRANT EXECUTE ON FUNCTION public.memory_recall(uuid, text, extensions.halfvec, text, integer, double precision) TO service_role;
GRANT EXECUTE ON FUNCTION public.memory_touch(uuid, uuid, interval) TO service_role;
GRANT EXECUTE ON FUNCTION public.memory_forget(uuid, text) TO service_role;

COMMENT ON FUNCTION public.memory_forget(uuid, text) IS
    'Deletes every entry of the user in the scope, whichever model made it. service_role only.';

-- ===========================================
-- RETENTION — delete expired entries
-- ===========================================

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
           FROM cron.job
          WHERE jobname = 'memory-entries-expire';

        PERFORM cron.schedule(
            'memory-entries-expire',
            '*/10 * * * *',
            $job$DELETE FROM memory.entries WHERE expires_at <= now()$job$
        );
    ELSE
        -- Recall hides expired rows either way, but nothing would delete them;
        -- the local replica has pg_cron too, so there is no case to skip for.
        RAISE EXCEPTION 'pg_cron is required: memory-entries-expire is what deletes expired entries';
    END IF;
END;
$$;

-- ===========================================
-- VERIFICATION
-- ===========================================

DO $$
DECLARE
    fn   text;
    role text;
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_class c
        JOIN pg_namespace n ON c.relnamespace = n.oid
        WHERE n.nspname = 'memory' AND c.relname = 'entries' AND c.relrowsecurity
    ) THEN
        RAISE EXCEPTION 'memory.entries must exist with RLS enabled';
    END IF;

    -- IF NOT EXISTS above would keep a same-named index of another shape.
    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        JOIN pg_class c ON c.oid = i.indexrelid
        JOIN pg_am a ON a.oid = c.relam
        JOIN pg_opclass o ON o.oid = i.indclass[0]
        JOIN pg_attribute att ON att.attrelid = i.indrelid AND att.attnum = i.indkey[0]
        WHERE c.relname = 'entries_embedding_idx'
          AND i.indrelid = 'memory.entries'::regclass
          AND i.indnatts = 1
          AND att.attname = 'embedding'
          AND a.amname = 'vchordrq'
          AND o.opcname = 'halfvec_cosine_ops'
          AND i.indpred IS NULL
          AND i.indexprs IS NULL
          AND i.indisvalid AND i.indisready
    ) THEN
        RAISE EXCEPTION 'memory.entries_embedding_idx must be a valid vchordrq halfvec_cosine_ops index on embedding';
    END IF;

    FOREACH fn IN ARRAY ARRAY[
        'public.memory_remember(uuid, text, text, extensions.halfvec, text, interval, jsonb)',
        'public.memory_recall(uuid, text, extensions.halfvec, text, integer, double precision)',
        'public.memory_touch(uuid, uuid, interval)',
        'public.memory_forget(uuid, text)'
    ] LOOP
        FOREACH role IN ARRAY ARRAY['anon', 'authenticated'] LOOP
            IF has_function_privilege(role, fn, 'EXECUTE') THEN
                RAISE EXCEPTION '% must not execute %', role, fn;
            END IF;
        END LOOP;
        IF NOT has_function_privilege('service_role', fn, 'EXECUTE') THEN
            RAISE EXCEPTION 'service_role must execute %', fn;
        END IF;
    END LOOP;

    FOREACH role IN ARRAY ARRAY['public', 'anon', 'authenticated'] LOOP
        IF has_schema_privilege(role, 'memory', 'USAGE') OR has_schema_privilege(role, 'memory', 'CREATE') THEN
            RAISE EXCEPTION '% must have no privileges on schema memory', role;
        END IF;
    END LOOP;
    IF has_schema_privilege('service_role', 'memory', 'CREATE') THEN
        RAISE EXCEPTION 'service_role must not create in schema memory';
    END IF;
    IF NOT has_schema_privilege('service_role', 'memory', 'USAGE')
       OR NOT has_table_privilege('service_role', 'memory.entries', 'SELECT')
       OR NOT has_table_privilege('service_role', 'memory.entries', 'DELETE') THEN
        RAISE EXCEPTION 'service_role requires schema usage and table select/delete';
    END IF;

    IF has_table_privilege('service_role', 'memory.entries', 'INSERT')
       OR has_table_privilege('service_role', 'memory.entries', 'UPDATE')
       OR has_table_privilege('service_role', 'memory.entries', 'TRUNCATE')
       OR has_table_privilege('authenticated', 'memory.entries', 'SELECT')
       OR has_table_privilege('anon', 'memory.entries', 'SELECT') THEN
        RAISE EXCEPTION 'memory.entries table grants are wider than intended';
    END IF;

    IF NOT EXISTS (SELECT 1 FROM cron.job WHERE jobname = 'memory-entries-expire') THEN
        RAISE EXCEPTION 'memory-entries-expire must be scheduled';
    END IF;

    RAISE NOTICE 'memory_schema_init.sql: memory schema, vchordrq index, grants, RPCs, retention verified.';
END;
$$ LANGUAGE plpgsql;

-- migrate:down

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
           FROM cron.job
          WHERE jobname = 'memory-entries-expire';
    END IF;
END;
$$;

DROP FUNCTION IF EXISTS public.memory_forget(uuid, text);
DROP FUNCTION IF EXISTS public.memory_touch(uuid, uuid, interval);
DROP FUNCTION IF EXISTS public.memory_recall(uuid, text, extensions.halfvec, text, integer, double precision);
DROP FUNCTION IF EXISTS public.memory_remember(uuid, text, text, extensions.halfvec, text, interval, jsonb);
DROP SCHEMA IF EXISTS memory CASCADE;

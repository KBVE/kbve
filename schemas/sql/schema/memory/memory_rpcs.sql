-- memory RPCs: remember, recall, touch and forget, service_role only. The
-- caller embeds and passes the vector in, so no provider key reaches the
-- database. Mirror of migration 20261006120000. Review surface only.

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

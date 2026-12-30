-- memory schema: short-term semantic memory. A user's text and its
-- 2048-dimension halfvec embedding, scoped and expired by pg_cron.
-- Mirror of migration 20261006120000. Review surface only.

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

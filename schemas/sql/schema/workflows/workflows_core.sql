-- Mirror of dbmate/migrations/20261118120000_workflows_schema_init.sql, 20261119110000_workflows_hardening.sql and 20261127143652_workflows_step_remote.sql (up).

CREATE SCHEMA IF NOT EXISTS workflows;

REVOKE ALL ON SCHEMA workflows FROM PUBLIC, anon, authenticated;
GRANT USAGE ON SCHEMA workflows TO service_role;

CREATE TABLE IF NOT EXISTS workflows.run (
    id           UUID        PRIMARY KEY,
    slug         TEXT        NOT NULL,
    definition   JSONB       NOT NULL,
    input        JSONB       NOT NULL DEFAULT '{}'::jsonb,
    status       TEXT        NOT NULL DEFAULT 'queued',
    error        TEXT,
    actor        UUID,
    trigger      TEXT        NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at   TIMESTAMPTZ,
    finished_at  TIMESTAMPTZ,
    CONSTRAINT workflows_run_slug_shape_chk
        CHECK (slug ~ '^[a-z0-9][a-z0-9-]{0,63}$'),
    CONSTRAINT workflows_run_definition_object_chk
        CHECK (jsonb_typeof(definition) = 'object'),
    CONSTRAINT workflows_run_input_object_chk
        CHECK (jsonb_typeof(input) = 'object'),
    CONSTRAINT workflows_run_status_chk
        CHECK (status IN ('queued', 'running', 'succeeded', 'failed', 'canceled')),
    CONSTRAINT workflows_run_trigger_chk
        CHECK (trigger IN ('manual', 'cron', 'webhook')),
    CONSTRAINT workflows_run_finished_when_terminal_chk
        CHECK ((status IN ('succeeded', 'failed', 'canceled')) = (finished_at IS NOT NULL))
);

CREATE INDEX IF NOT EXISTS workflows_run_created_idx
    ON workflows.run (created_at DESC);

CREATE INDEX IF NOT EXISTS workflows_run_slug_created_idx
    ON workflows.run (slug, created_at DESC);

CREATE INDEX IF NOT EXISTS workflows_run_open_idx
    ON workflows.run (created_at)
    WHERE status IN ('queued', 'running');

CREATE TABLE IF NOT EXISTS workflows.step (
    run_id       UUID        NOT NULL REFERENCES workflows.run (id) ON DELETE CASCADE,
    step_id      TEXT        NOT NULL,
    status       TEXT        NOT NULL,
    attempt      INT         NOT NULL DEFAULT 0,
    input        JSONB,
    output       JSONB,
    error        TEXT,
    started_at   TIMESTAMPTZ,
    finished_at  TIMESTAMPTZ,
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (run_id, step_id),
    CONSTRAINT workflows_step_id_shape_chk
        CHECK (step_id ~ '^[a-z0-9_]{1,64}$'),
    CONSTRAINT workflows_step_status_chk
        CHECK (status IN ('pending', 'running', 'succeeded', 'failed', 'skipped', 'blocked', 'canceled')),
    CONSTRAINT workflows_step_attempt_chk
        CHECK (attempt >= 0)
);

-- A run row is the summary the list shows; steps carry the payloads, so the
-- list never drags step output along.

CREATE OR REPLACE FUNCTION workflows._run_json(r workflows.run)
RETURNS JSONB
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT jsonb_build_object(
        'id', r.id,
        'slug', r.slug,
        'definition', r.definition,
        'input', r.input,
        'status', r.status,
        'error', r.error,
        'actor', r.actor,
        'trigger', r.trigger,
        'created_at', r.created_at,
        'started_at', r.started_at,
        'finished_at', r.finished_at
    );
$$;

CREATE OR REPLACE FUNCTION workflows._detail_json(r workflows.run)
RETURNS JSONB
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT workflows._run_json(r) || jsonb_build_object(
        'steps',
        COALESCE((
            SELECT jsonb_agg(jsonb_build_object(
                'step_id', s.step_id,
                'status', s.status,
                'attempt', s.attempt,
                'input', s.input,
                'output', s.output,
                'error', s.error,
                'started_at', s.started_at,
                'finished_at', s.finished_at
            ) ORDER BY s.started_at NULLS LAST, s.step_id)
            FROM workflows.step s
            WHERE s.run_id = r.id
        ), '[]'::jsonb)
    );
$$;

CREATE OR REPLACE FUNCTION workflows.service_run_create(
    p_id         UUID,
    p_slug       TEXT,
    p_definition JSONB,
    p_input      JSONB,
    p_actor      UUID,
    p_trigger    TEXT
)
RETURNS VOID
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    INSERT INTO workflows.run (id, slug, definition, input, actor, trigger)
    VALUES (p_id, p_slug, p_definition, COALESCE(p_input, '{}'::jsonb), p_actor, p_trigger);
$$;

CREATE OR REPLACE FUNCTION workflows.service_run_set(
    p_id          UUID,
    p_status      TEXT,
    p_error       TEXT,
    p_started_at  TIMESTAMPTZ,
    p_finished_at TIMESTAMPTZ
)
RETURNS VOID
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    UPDATE workflows.run
       SET status = p_status,
           error = left(p_error, 4000),
           started_at = p_started_at,
           finished_at = p_finished_at
     WHERE id = p_id;
$$;

CREATE OR REPLACE FUNCTION workflows.service_step_put(
    p_run_id      UUID,
    p_step_id     TEXT,
    p_status      TEXT,
    p_attempt     INT,
    p_input       JSONB,
    p_output      JSONB,
    p_error       TEXT,
    p_started_at  TIMESTAMPTZ,
    p_finished_at TIMESTAMPTZ
)
RETURNS VOID
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    INSERT INTO workflows.step (
        run_id, step_id, status, attempt, input, output, error, started_at, finished_at
    )
    VALUES (
        p_run_id, p_step_id, p_status, p_attempt, p_input, p_output,
        left(p_error, 4000), p_started_at, p_finished_at
    )
    ON CONFLICT (run_id, step_id) DO UPDATE
        SET status = EXCLUDED.status,
            attempt = EXCLUDED.attempt,
            input = EXCLUDED.input,
            output = EXCLUDED.output,
            error = EXCLUDED.error,
            started_at = EXCLUDED.started_at,
            finished_at = EXCLUDED.finished_at,
            updated_at = now();
$$;

CREATE OR REPLACE FUNCTION workflows.service_runs_unfinished()
RETURNS JSONB
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT COALESCE(jsonb_agg(workflows._detail_json(r) ORDER BY r.created_at), '[]'::jsonb)
    FROM workflows.run r
    WHERE r.status IN ('queued', 'running');
$$;

CREATE OR REPLACE FUNCTION workflows.service_runs_list(p_slug TEXT, p_limit INT)
RETURNS JSONB
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT COALESCE(jsonb_agg(workflows._run_json(r) ORDER BY r.created_at DESC), '[]'::jsonb)
    FROM (
        SELECT *
        FROM workflows.run
        WHERE p_slug IS NULL OR slug = p_slug
        ORDER BY created_at DESC
        LIMIT LEAST(GREATEST(COALESCE(p_limit, 25), 1), 100)
    ) r;
$$;

CREATE OR REPLACE FUNCTION workflows.service_run_get(p_id UUID)
RETURNS JSONB
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT workflows._detail_json(r) FROM workflows.run r WHERE r.id = p_id;
$$;

CREATE OR REPLACE FUNCTION workflows.service_runs_prune(p_keep_days INT)
RETURNS BIGINT
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    WITH gone AS (
        DELETE FROM workflows.run
        WHERE finished_at IS NOT NULL
          AND created_at < now() - make_interval(days => GREATEST(p_keep_days, 1))
        RETURNING 1
    )
    SELECT count(*) FROM gone;
$$;

REVOKE ALL ON FUNCTION workflows._run_json(workflows.run) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows._detail_json(workflows.run) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows.service_run_create(UUID, TEXT, JSONB, JSONB, UUID, TEXT) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows.service_run_set(UUID, TEXT, TEXT, TIMESTAMPTZ, TIMESTAMPTZ) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows.service_step_put(UUID, TEXT, TEXT, INT, JSONB, JSONB, TEXT, TIMESTAMPTZ, TIMESTAMPTZ) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows.service_runs_unfinished() FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows.service_runs_list(TEXT, INT) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows.service_run_get(UUID) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows.service_runs_prune(INT) FROM PUBLIC, anon, authenticated;

GRANT EXECUTE ON FUNCTION workflows.service_run_create(UUID, TEXT, JSONB, JSONB, UUID, TEXT) TO service_role;
GRANT EXECUTE ON FUNCTION workflows.service_run_set(UUID, TEXT, TEXT, TIMESTAMPTZ, TIMESTAMPTZ) TO service_role;
GRANT EXECUTE ON FUNCTION workflows.service_step_put(UUID, TEXT, TEXT, INT, JSONB, JSONB, TEXT, TIMESTAMPTZ, TIMESTAMPTZ) TO service_role;
GRANT EXECUTE ON FUNCTION workflows.service_runs_unfinished() TO service_role;
GRANT EXECUTE ON FUNCTION workflows.service_runs_list(TEXT, INT) TO service_role;
GRANT EXECUTE ON FUNCTION workflows.service_run_get(UUID) TO service_role;
GRANT EXECUTE ON FUNCTION workflows.service_runs_prune(INT) TO service_role;

NOTIFY pgrst, 'reload schema';


-- Review findings on 20261118120000 (docs/plans/sql-migration-audit).

-- No table grants exist today, so nothing reads these but the definer
-- functions; RLS keeps it that way if a grant is ever added.
ALTER TABLE workflows.run ENABLE ROW LEVEL SECURITY;
ALTER TABLE workflows.step ENABLE ROW LEVEL SECURITY;

-- A NULL here used to mean "older than a day" through GREATEST(NULL, 1).
CREATE OR REPLACE FUNCTION workflows.service_runs_prune(p_keep_days INT)
RETURNS BIGINT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_n BIGINT;
BEGIN
    IF p_keep_days IS NULL OR p_keep_days < 1 THEN
        RAISE EXCEPTION 'p_keep_days must be at least 1' USING ERRCODE = '22023';
    END IF;
    WITH gone AS (
        DELETE FROM workflows.run
        WHERE finished_at IS NOT NULL
          AND created_at < now() - make_interval(days => p_keep_days)
        RETURNING 1
    )
    SELECT count(*) INTO v_n FROM gone;
    RETURN v_n;
END;
$$;

-- Resume reads these at start-up; a backlog must not make that one response
-- unbounded. The oldest come first, so the rest resume on the next start.
CREATE OR REPLACE FUNCTION workflows.service_runs_unfinished()
RETURNS JSONB
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT COALESCE(jsonb_agg(workflows._detail_json(r) ORDER BY r.created_at), '[]'::jsonb)
    FROM (
        SELECT *
        FROM workflows.run
        WHERE status IN ('queued', 'running')
        ORDER BY created_at
        LIMIT 200
    ) r;
$$;

-- A finished run stays finished.
CREATE OR REPLACE FUNCTION workflows.service_run_set(
    p_id          UUID,
    p_status      TEXT,
    p_error       TEXT,
    p_started_at  TIMESTAMPTZ,
    p_finished_at TIMESTAMPTZ
)
RETURNS VOID
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    UPDATE workflows.run
       SET status = p_status,
           error = left(p_error, 4000),
           started_at = p_started_at,
           finished_at = p_finished_at
     WHERE id = p_id
       AND status IN ('queued', 'running');
$$;

REVOKE ALL ON FUNCTION workflows.service_runs_prune(INT) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows.service_runs_unfinished() FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION workflows.service_run_set(UUID, TEXT, TEXT, TIMESTAMPTZ, TIMESTAMPTZ) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION workflows.service_runs_prune(INT) TO service_role;
GRANT EXECUTE ON FUNCTION workflows.service_runs_unfinished() TO service_role;
GRANT EXECUTE ON FUNCTION workflows.service_run_set(UUID, TEXT, TEXT, TIMESTAMPTZ, TIMESTAMPTZ) TO service_role;

NOTIFY pgrst, 'reload schema';


-- The job or VM a running step waits on, so a restart can cancel it before
-- running the step again.
ALTER TABLE workflows.step ADD COLUMN IF NOT EXISTS remote JSONB;

DROP FUNCTION IF EXISTS workflows.service_step_put(UUID, TEXT, TEXT, INT, JSONB, JSONB, TEXT, TIMESTAMPTZ, TIMESTAMPTZ);

CREATE OR REPLACE FUNCTION workflows.service_step_put(
    p_run_id      UUID,
    p_step_id     TEXT,
    p_status      TEXT,
    p_attempt     INT,
    p_input       JSONB,
    p_output      JSONB,
    p_error       TEXT,
    p_started_at  TIMESTAMPTZ,
    p_finished_at TIMESTAMPTZ,
    p_remote      JSONB DEFAULT NULL
)
RETURNS VOID
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    INSERT INTO workflows.step (
        run_id, step_id, status, attempt, input, output, error, started_at, finished_at, remote
    )
    VALUES (
        p_run_id, p_step_id, p_status, p_attempt, p_input, p_output,
        left(p_error, 4000), p_started_at, p_finished_at, p_remote
    )
    ON CONFLICT (run_id, step_id) DO UPDATE
        SET status = EXCLUDED.status,
            attempt = EXCLUDED.attempt,
            input = EXCLUDED.input,
            output = EXCLUDED.output,
            error = EXCLUDED.error,
            started_at = EXCLUDED.started_at,
            finished_at = EXCLUDED.finished_at,
            remote = EXCLUDED.remote,
            updated_at = now();
$$;

CREATE OR REPLACE FUNCTION workflows._detail_json(r workflows.run)
RETURNS JSONB
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT workflows._run_json(r) || jsonb_build_object(
        'steps',
        COALESCE((
            SELECT jsonb_agg(jsonb_build_object(
                'step_id', s.step_id,
                'status', s.status,
                'attempt', s.attempt,
                'input', s.input,
                'output', s.output,
                'error', s.error,
                'started_at', s.started_at,
                'finished_at', s.finished_at,
                'remote', s.remote
            ) ORDER BY s.started_at NULLS LAST, s.step_id)
            FROM workflows.step s
            WHERE s.run_id = r.id
        ), '[]'::jsonb)
    );
$$;

REVOKE ALL ON FUNCTION workflows.service_step_put(UUID, TEXT, TEXT, INT, JSONB, JSONB, TEXT, TIMESTAMPTZ, TIMESTAMPTZ, JSONB) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION workflows.service_step_put(UUID, TEXT, TEXT, INT, JSONB, JSONB, TEXT, TIMESTAMPTZ, TIMESTAMPTZ, JSONB) TO service_role;

NOTIFY pgrst, 'reload schema';

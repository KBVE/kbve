-- migrate:up

-- The job or VM a running step waits on, so a restart can cancel it before
-- running the step again.
ALTER TABLE workflows.step ADD COLUMN remote JSONB;

DROP FUNCTION workflows.service_step_put(UUID, TEXT, TEXT, INT, JSONB, JSONB, TEXT, TIMESTAMPTZ, TIMESTAMPTZ);

CREATE FUNCTION workflows.service_step_put(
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

-- migrate:down

DROP FUNCTION workflows.service_step_put(UUID, TEXT, TEXT, INT, JSONB, JSONB, TEXT, TIMESTAMPTZ, TIMESTAMPTZ, JSONB);

CREATE FUNCTION workflows.service_step_put(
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

ALTER TABLE workflows.step DROP COLUMN remote;

REVOKE ALL ON FUNCTION workflows.service_step_put(UUID, TEXT, TEXT, INT, JSONB, JSONB, TEXT, TIMESTAMPTZ, TIMESTAMPTZ) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION workflows.service_step_put(UUID, TEXT, TEXT, INT, JSONB, JSONB, TEXT, TIMESTAMPTZ, TIMESTAMPTZ) TO service_role;

NOTIFY pgrst, 'reload schema';

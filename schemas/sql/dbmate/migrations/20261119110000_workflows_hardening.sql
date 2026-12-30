-- migrate:up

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

-- migrate:down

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

ALTER TABLE workflows.step DISABLE ROW LEVEL SECURITY;
ALTER TABLE workflows.run DISABLE ROW LEVEL SECURITY;

NOTIFY pgrst, 'reload schema';

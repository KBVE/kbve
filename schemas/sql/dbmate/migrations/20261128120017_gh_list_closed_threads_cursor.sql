-- migrate:up

SET search_path = '';

-- p_offset lets the backfill walk every page; p_limit alone answers as before.
DROP FUNCTION IF EXISTS gh.list_closed_issue_threads(INT);

CREATE FUNCTION gh.list_closed_issue_threads(p_limit INT DEFAULT 500, p_offset INT DEFAULT 0)
RETURNS SETOF gh.issue
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
ROWS 500
COST 50
AS $$
    SELECT *
    FROM gh.issue
    WHERE state = 'closed'
      AND discord_thread_id IS NOT NULL
    ORDER BY closed_at DESC NULLS LAST, owner, repo, number DESC
    LIMIT LEAST(GREATEST(p_limit, 1), 2000)
    OFFSET GREATEST(p_offset, 0);
$$;

ALTER FUNCTION gh.list_closed_issue_threads(INT, INT) OWNER TO service_role;
REVOKE ALL ON FUNCTION gh.list_closed_issue_threads(INT, INT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION gh.list_closed_issue_threads(INT, INT) TO service_role;

COMMENT ON FUNCTION gh.list_closed_issue_threads(INT, INT) IS
'Closed issues that still carry a discord_thread_id, most-recently-closed first (closed_at DESC), a page of at most 2000 from p_offset. Feeds the one-shot GH_SYNC_BACKFILL_ON_START sweep that archives/locks threads for issues closed before VS6 was live.';

NOTIFY pgrst, 'reload schema';

-- migrate:down

SET search_path = '';

DROP FUNCTION IF EXISTS gh.list_closed_issue_threads(INT, INT);

CREATE FUNCTION gh.list_closed_issue_threads(p_limit INT DEFAULT 500)
RETURNS SETOF gh.issue
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
ROWS 500
COST 50
AS $$
    SELECT *
    FROM gh.issue
    WHERE state = 'closed'
      AND discord_thread_id IS NOT NULL
    ORDER BY closed_at DESC NULLS LAST, owner, repo, number DESC
    LIMIT LEAST(GREATEST(p_limit, 1), 2000);
$$;

ALTER FUNCTION gh.list_closed_issue_threads(INT) OWNER TO service_role;
REVOKE ALL ON FUNCTION gh.list_closed_issue_threads(INT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION gh.list_closed_issue_threads(INT) TO service_role;

COMMENT ON FUNCTION gh.list_closed_issue_threads(INT) IS
'Closed issues that still carry a discord_thread_id, most-recently-closed first (closed_at DESC), capped at 2000. Feeds the one-shot GH_SYNC_BACKFILL_ON_START sweep that archives/locks threads for issues closed before VS6 was live.';

NOTIFY pgrst, 'reload schema';

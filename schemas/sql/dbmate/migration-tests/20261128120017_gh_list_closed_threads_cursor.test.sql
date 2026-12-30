-- Companion test fixtures for 20261128120017_gh_list_closed_threads_cursor.
-- Run via: ./test-migration.sh 20261128120017_gh_list_closed_threads_cursor
--
-- After up: pages walked by offset cover every closed issue with a thread
-- once, in the order of a single read, ties and NULL closed_at included; a
-- caller that sends only p_limit, or a negative offset, starts at the first
-- row; the function keeps its definer, search_path, row estimate and grants.
-- After down: the one-argument function is back with the same attributes.

-- SEED

DELETE FROM gh.issue WHERE owner = 'mtcursor';
-- 1..4 closed at two shared times, 5 and 8 with no closed_at, 6 open, 7 with
-- no thread; only 1..5 and 8 qualify.
INSERT INTO gh.issue (owner, repo, number, title, state, html_url, github_created_at, github_updated_at,
                      closed_at, discord_guild_id, discord_channel_id, discord_thread_id)
SELECT 'mtcursor', 'r', n, 'issue ' || n,
       CASE WHEN n = 6 THEN 'open' ELSE 'closed' END,
       'https://example.invalid/' || n, timestamptz '2026-01-01', timestamptz '2026-01-02',
       CASE WHEN n IN (1, 2) THEN timestamptz '2026-02-02'
            WHEN n IN (3, 4, 7) THEN timestamptz '2026-02-01'
            ELSE NULL END,
       CASE WHEN n = 7 THEN NULL ELSE 800001 END,
       CASE WHEN n = 7 THEN NULL ELSE 800002 END,
       CASE WHEN n = 7 THEN NULL ELSE 900000 + n END
FROM generate_series(1, 8) AS n;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_all   TEXT[];
    v_paged TEXT[] := '{}';
    v_page  TEXT[];
    v_off   INT := 0;
    v_first TEXT;
    v_fn    RECORD;
BEGIN
    SELECT array_agg(t.owner || '/' || t.number ORDER BY t.ordinality) INTO v_all
      FROM gh.list_closed_issue_threads(p_limit => 2000) WITH ORDINALITY AS t
     WHERE t.owner = 'mtcursor';
    IF v_all IS DISTINCT FROM ARRAY['mtcursor/2','mtcursor/1','mtcursor/4','mtcursor/3','mtcursor/8','mtcursor/5'] THEN
        RAISE EXCEPTION 'fail: one read gave %', v_all;
    END IF;

    LOOP
        SELECT array_agg(t.owner || '/' || t.number ORDER BY t.ordinality) INTO v_page
          FROM gh.list_closed_issue_threads(p_limit => 2, p_offset => v_off) WITH ORDINALITY AS t;
        EXIT WHEN v_page IS NULL;
        v_paged := v_paged || v_page;
        v_off := v_off + 2;
        IF v_off > 100000 THEN
            RAISE EXCEPTION 'fail: paging never ended, p_offset is not applied';
        END IF;
    END LOOP;
    SELECT array_agg(x ORDER BY i) INTO v_paged
      FROM unnest(v_paged) WITH ORDINALITY AS u(x, i) WHERE x LIKE 'mtcursor/%';
    IF v_paged IS DISTINCT FROM v_all THEN
        RAISE EXCEPTION 'fail: paged % differs from one read %', v_paged, v_all;
    END IF;

    SELECT t.owner || '/' || t.number INTO v_first
      FROM gh.list_closed_issue_threads(p_limit => 2000) WITH ORDINALITY AS t WHERE t.ordinality = 1;
    IF (SELECT t.owner || '/' || t.number FROM gh.list_closed_issue_threads(p_limit => 1) AS t) IS DISTINCT FROM v_first
       OR (SELECT t.owner || '/' || t.number FROM gh.list_closed_issue_threads(p_limit => 1, p_offset => -5) AS t) IS DISTINCT FROM v_first THEN
        RAISE EXCEPTION 'fail: p_limit alone or a negative offset does not start at the first row';
    END IF;

    IF to_regprocedure('gh.list_closed_issue_threads(integer)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the one-argument function is still there beside the new one';
    END IF;
    SELECT p.prosecdef, p.proconfig, p.prorows, p.procost, p.provolatile, r.rolname INTO v_fn
      FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
     WHERE p.oid = 'gh.list_closed_issue_threads(integer,integer)'::regprocedure;
    IF NOT v_fn.prosecdef OR v_fn.proconfig IS DISTINCT FROM ARRAY['search_path=""']
       OR v_fn.prorows <> 500 OR v_fn.procost <> 50 OR v_fn.provolatile <> 's' OR v_fn.rolname <> 'service_role' THEN
        RAISE EXCEPTION 'fail: attributes changed: %', v_fn;
    END IF;
    IF has_function_privilege('anon', 'gh.list_closed_issue_threads(integer,integer)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'gh.list_closed_issue_threads(integer,integer)', 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'gh.list_closed_issue_threads(integer,integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: list_closed_issue_threads is callable by the wrong roles';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    v_fn RECORD;
BEGIN
    IF to_regprocedure('gh.list_closed_issue_threads(integer,integer)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: down left the two-argument function';
    END IF;
    IF to_regprocedure('gh.list_closed_issue_threads(integer)') IS NULL
       OR NOT has_function_privilege('service_role', 'gh.list_closed_issue_threads(integer)', 'EXECUTE')
       OR has_function_privilege('anon', 'gh.list_closed_issue_threads(integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore the one-argument function and its grants';
    END IF;
    SELECT p.prosecdef, p.proconfig, p.prorows, p.procost, r.rolname INTO v_fn
      FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
     WHERE p.oid = 'gh.list_closed_issue_threads(integer)'::regprocedure;
    IF NOT v_fn.prosecdef OR v_fn.proconfig IS DISTINCT FROM ARRAY['search_path=""']
       OR v_fn.prorows <> 500 OR v_fn.procost <> 50 OR v_fn.rolname <> 'service_role' THEN
        RAISE EXCEPTION 'fail: down restored different attributes: %', v_fn;
    END IF;
    IF (SELECT count(*) FROM gh.list_closed_issue_threads(5) WHERE owner = 'mtcursor') <> 5 THEN
        RAISE EXCEPTION 'fail: the restored function does not read the seeded rows';
    END IF;
    DELETE FROM gh.issue WHERE owner = 'mtcursor';
END
$$;

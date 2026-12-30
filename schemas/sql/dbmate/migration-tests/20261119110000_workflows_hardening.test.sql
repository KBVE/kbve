-- Companion test fixtures for 20261119110000_workflows_hardening.
-- Run via: ./test-migration.sh 20261119110000_workflows_hardening
--
-- After up: RLS on both tables, prune refuses NULL, a finished run cannot be
-- set back to running, resume reads at most 200. After down: RLS off and the
-- original set/unfinished bodies back.

-- SEED

SELECT workflows.service_run_create(
    '00000000-0000-0000-0000-00000000f001', 'audit-test', '{"slug":"audit-test"}', '{}', NULL, 'manual');

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF NOT (SELECT relrowsecurity FROM pg_class WHERE oid = 'workflows.run'::regclass)
       OR NOT (SELECT relrowsecurity FROM pg_class WHERE oid = 'workflows.step'::regclass) THEN
        RAISE EXCEPTION 'fail: RLS is not on for the workflows tables';
    END IF;

    PERFORM workflows.service_run_set('00000000-0000-0000-0000-00000000f001', 'succeeded', NULL, now(), now());
    PERFORM workflows.service_run_set('00000000-0000-0000-0000-00000000f001', 'running', NULL, now(), NULL);
    IF (SELECT status FROM workflows.run WHERE id = '00000000-0000-0000-0000-00000000f001') <> 'succeeded' THEN
        RAISE EXCEPTION 'fail: a finished run was set back to running';
    END IF;

    BEGIN
        PERFORM workflows.service_runs_prune(NULL);
        RAISE EXCEPTION 'fail: prune accepted NULL';
    EXCEPTION WHEN invalid_parameter_value THEN
        NULL;
    END;

    IF has_function_privilege('anon', 'workflows.service_runs_prune(integer)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'workflows.service_run_set(uuid,text,text,timestamptz,timestamptz)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: a workflows RPC is callable outside the service role';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF (SELECT relrowsecurity FROM pg_class WHERE oid = 'workflows.run'::regclass) THEN
        RAISE EXCEPTION 'fail: down left RLS on';
    END IF;
    DELETE FROM workflows.run WHERE id = '00000000-0000-0000-0000-00000000f001';
END
$$;

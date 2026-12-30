-- Companion test fixtures for 20261127143652_workflows_step_remote.
-- Run via: ./test-migration.sh 20261127143652_workflows_step_remote
--
-- After up: a step keeps its remote and reads it back, a caller that sends no
-- p_remote still saves and clears it, and only the service role can call the
-- new signature. After down: the column and the old signature are back as
-- they were.

-- SEED

SELECT workflows.service_run_create(
    '00000000-0000-0000-0000-00000000f002', 'remote-test', '{"slug":"remote-test"}', '{}', NULL, 'manual');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_detail JSONB;
BEGIN
    PERFORM workflows.service_step_put(
        p_run_id => '00000000-0000-0000-0000-00000000f002', p_step_id => 'a', p_status => 'running',
        p_attempt => 1, p_input => NULL, p_output => NULL, p_error => NULL,
        p_started_at => now(), p_finished_at => NULL, p_remote => '{"windmill":"job-1"}');
    v_detail := workflows.service_run_get('00000000-0000-0000-0000-00000000f002');
    IF v_detail #> '{steps,0,remote}' IS DISTINCT FROM '{"windmill":"job-1"}'::jsonb THEN
        RAISE EXCEPTION 'fail: remote not read back, got %', v_detail #> '{steps,0}';
    END IF;

    PERFORM workflows.service_step_put(
        p_run_id => '00000000-0000-0000-0000-00000000f002', p_step_id => 'a', p_status => 'succeeded',
        p_attempt => 1, p_input => NULL, p_output => '1', p_error => NULL,
        p_started_at => now(), p_finished_at => now());
    IF (SELECT remote FROM workflows.step
         WHERE run_id = '00000000-0000-0000-0000-00000000f002' AND step_id = 'a') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a put without p_remote left the old remote';
    END IF;

    IF has_function_privilege('anon', 'workflows.service_step_put(uuid,text,text,integer,jsonb,jsonb,text,timestamptz,timestamptz,jsonb)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'workflows.service_step_put(uuid,text,text,integer,jsonb,jsonb,text,timestamptz,timestamptz,jsonb)', 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'workflows.service_step_put(uuid,text,text,integer,jsonb,jsonb,text,timestamptz,timestamptz,jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_step_put is callable by the wrong roles';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'workflows' AND table_name = 'step' AND column_name = 'remote') THEN
        RAISE EXCEPTION 'fail: down left the remote column';
    END IF;
    IF to_regprocedure('workflows.service_step_put(uuid,text,text,integer,jsonb,jsonb,text,timestamptz,timestamptz)') IS NULL
       OR NOT has_function_privilege('service_role', 'workflows.service_step_put(uuid,text,text,integer,jsonb,jsonb,text,timestamptz,timestamptz)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore the old service_step_put';
    END IF;
    DELETE FROM workflows.run WHERE id = '00000000-0000-0000-0000-00000000f002';
END
$$;

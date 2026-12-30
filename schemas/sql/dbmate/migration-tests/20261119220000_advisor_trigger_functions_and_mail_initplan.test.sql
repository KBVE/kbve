-- Companion test fixtures for 20261119220000_advisor_trigger_functions_and_mail_initplan.
-- Run via: ./test-migration.sh 20261119220000_advisor_trigger_functions_and_mail_initplan
--
-- After up: no trigger function in the listed schemas is executable by anon
-- or authenticated, a signed-in client's write still fires its triggers, and
-- mail's policy wraps auth.uid(). After down: the policy is back as it was.

-- SEED
DO $$
DECLARE
    f regprocedure;
BEGIN
    FOR f IN SELECT p.oid::regprocedure FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
              WHERE p.prorettype = 'trigger'::regtype AND n.nspname = 'meme'
    LOOP
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO anon, authenticated', f);
    END LOOP;
END
$$;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_left TEXT;
    v_user UUID := gen_random_uuid();
    v_id   TEXT;
    v_before TIMESTAMPTZ;
BEGIN
    SELECT string_agg(p.oid::regprocedure::text, ', ') INTO v_left
      FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
     WHERE p.prorettype = 'trigger'::regtype
       AND n.nspname IN ('public', 'tracker', 'profile', 'rentearth', 'meme', 'discordsh', 'forum', 'mc', 'gh', 'authz', 'workflows')
       AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.objid = p.oid AND d.deptype = 'e')
       AND (has_function_privilege('anon', p.oid, 'EXECUTE') OR has_function_privilege('authenticated', p.oid, 'EXECUTE'));
    IF v_left IS NOT NULL THEN
        RAISE EXCEPTION 'fail: still executable by anon/authenticated: %', v_left;
    END IF;

    -- A client write still runs the meme triggers: the protect trigger resets
    -- a client-set counter on a fresh collection.
    INSERT INTO auth.users (id) VALUES (v_user);
    PERFORM set_config('request.jwt.claims', json_build_object('sub', v_user, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    INSERT INTO meme.meme_collections (owner_id, name, meme_count)
    VALUES (v_user, 'trigger-check', 999) RETURNING id INTO v_id;
    EXECUTE 'RESET ROLE';
    IF (SELECT meme_count FROM meme.meme_collections WHERE id = v_id) <> 0 THEN
        RAISE EXCEPTION 'fail: the insert trigger did not fire after the revoke';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_policy WHERE polrelid = 'mail.messages'::regclass AND polname = 'messages_select_own'
           AND pg_get_expr(polqual, polrelid) ~* '\(\s*SELECT\s+(auth\.)?uid\(\)'
    ) THEN
        RAISE EXCEPTION 'fail: messages_select_own still calls auth.uid() per row';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM pg_policy WHERE polrelid = 'mail.messages'::regclass AND polname = 'messages_select_own'
           AND pg_get_expr(polqual, polrelid) ~* '\(\s*SELECT\s+(auth\.)?uid\(\)'
    ) THEN
        RAISE EXCEPTION 'fail: down left the wrapped policy';
    END IF;
END
$$;

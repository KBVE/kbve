-- migrate:up

-- From the first production advisor run (advisor.lints).

-- Trigger functions anon and authenticated could EXECUTE: 32 of the
-- *_security_definer_function_executable warnings. A trigger function cannot
-- usefully be called over /rpc, and Postgres checks EXECUTE on it only when a
-- trigger is created, never when one fires, so revoking it changes nothing a
-- table write does. storage.* is left to storage-api, which owns it.
DO $$
DECLARE
    f regprocedure;
BEGIN
    FOR f IN
        SELECT p.oid::regprocedure
          FROM pg_proc p
          JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE p.prorettype = 'trigger'::regtype
           AND n.nspname IN ('public', 'tracker', 'profile', 'rentearth', 'meme',
                             'discordsh', 'forum', 'mc', 'gh', 'authz', 'workflows')
           AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.objid = p.oid AND d.deptype = 'e')
    LOOP
        EXECUTE format('REVOKE EXECUTE ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
    END LOOP;
END
$$;

-- auth_rls_initplan: the policy called auth.uid() once per row instead of
-- once per statement.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_policy WHERE polrelid = to_regclass('mail.messages') AND polname = 'messages_select_own') THEN
        ALTER POLICY messages_select_own ON mail.messages USING (user_id = (SELECT auth.uid()));
    END IF;
END
$$;

-- migrate:down

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_policy WHERE polrelid = to_regclass('mail.messages') AND polname = 'messages_select_own') THEN
        ALTER POLICY messages_select_own ON mail.messages USING (user_id = auth.uid());
    END IF;
END
$$;

-- The grants are not restored: they let anon call trigger functions over
-- /rpc and served nothing.

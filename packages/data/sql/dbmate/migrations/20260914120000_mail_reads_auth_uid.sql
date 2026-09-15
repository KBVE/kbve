-- migrate:up

-- MAIL READS STOP TAKING THE MAILBOX OWNER AS A PARAMETER
--
-- Every read took `p_user_id` and was granted to service_role, so Postgres had
-- no idea whose mailbox was being asked for -- it trusted the caller to pass
-- the id it had verified. The only thing standing between "read my inbox" and
-- "read anyone's inbox" was application code in services/mail deriving `sub`
-- correctly, plus the secrecy of a service_role key that ~14 unrelated
-- workloads in this monorepo hold.
--
-- The identity now comes from the JWT PostgREST already verified, via
-- auth.uid(), and the reads are granted to `authenticated` instead. A caller
-- cannot name a victim because there is no parameter to name one with, and a
-- stolen service_role key cannot forge one: it is a JWT signed with a secret
-- its holder does not have, so it carries no `sub` and auth.uid() is NULL.
--
-- The parameterised implementations are not restated here. `ALTER FUNCTION
-- ... SET SCHEMA` moves the definitions that six earlier migrations arrived at
-- into the `mail` schema, which PGRST_DB_SCHEMAS does not expose -- so they
-- become unreachable over PostgREST by structure rather than by grant -- and
-- the public names are then free for the wrappers.
--
-- ROLLOUT: this closes the old door in the same step that opens the new one,
-- so a running image that still calls the parameterised functions gets errors
-- on reads until it is replaced. Reads only; send and ingest are untouched.
-- Apply with the matching services/mail and herbmail-api images.

-- 1. MOVE THE IMPLEMENTATIONS OUT OF REACH -------------------------------

ALTER FUNCTION public.herbmail_inbox_list(uuid, integer, timestamptz, uuid, text)
    SET SCHEMA mail;
ALTER FUNCTION mail.herbmail_inbox_list(uuid, integer, timestamptz, uuid, text)
    RENAME TO inbox_list;

ALTER FUNCTION public.herbmail_message_get(uuid, uuid) SET SCHEMA mail;
ALTER FUNCTION mail.herbmail_message_get(uuid, uuid) RENAME TO message_get;

ALTER FUNCTION public.herbmail_mailbox_stats(uuid) SET SCHEMA mail;
ALTER FUNCTION mail.herbmail_mailbox_stats(uuid) RENAME TO mailbox_stats;

ALTER FUNCTION public.herbmail_thread_list(uuid, integer, timestamptz, uuid, text)
    SET SCHEMA mail;
ALTER FUNCTION mail.herbmail_thread_list(uuid, integer, timestamptz, uuid, text)
    RENAME TO thread_list;

ALTER FUNCTION public.herbmail_thread_get(uuid, uuid, integer) SET SCHEMA mail;
ALTER FUNCTION mail.herbmail_thread_get(uuid, uuid, integer) RENAME TO thread_get;

ALTER FUNCTION public.herbmail_friend_list(uuid, integer, timestamptz, uuid)
    SET SCHEMA mail;
ALTER FUNCTION mail.herbmail_friend_list(uuid, integer, timestamptz, uuid)
    RENAME TO friend_list;

-- Grants travel with the function, so the service_role EXECUTE the public names
-- carried came along. Drop it: the wrappers are the only supported entry point,
-- and these are reachable from nothing but a definer function owned by postgres.
REVOKE ALL ON FUNCTION mail.inbox_list(uuid, integer, timestamptz, uuid, text)
    FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.message_get(uuid, uuid)
    FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.mailbox_stats(uuid)
    FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.thread_list(uuid, integer, timestamptz, uuid, text)
    FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.thread_get(uuid, uuid, integer)
    FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.friend_list(uuid, integer, timestamptz, uuid)
    FROM PUBLIC, anon, authenticated, service_role;

-- 2. THE WRAPPERS --------------------------------------------------------
--
-- plpgsql rather than sql so an absent identity raises instead of quietly
-- reading as NULL. 28000 is invalid_authorization_specification, which
-- PostgREST surfaces as a 401 rather than a 500.
--
-- auth.uid() is schema-qualified because search_path is pinned empty.

CREATE OR REPLACE FUNCTION public.herbmail_inbox_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    RETURN mail.inbox_list(v_uid, p_limit, p_before, p_before_id, p_direction);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_message_get(p_id uuid)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    RETURN mail.message_get(v_uid, p_id);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_mailbox_stats()
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    RETURN mail.mailbox_stats(v_uid);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    RETURN mail.thread_list(v_uid, p_limit, p_before, p_before_id, p_direction);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_get(
    p_thread_id uuid,
    p_limit     integer DEFAULT 100
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    RETURN mail.thread_get(v_uid, p_thread_id, p_limit);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_friend_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    RETURN mail.friend_list(v_uid, p_limit, p_before, p_before_id);
END;
$$;

-- 3. OWNERSHIP AND GRANTS ------------------------------------------------

ALTER FUNCTION public.herbmail_inbox_list(integer, timestamptz, uuid, text) OWNER TO postgres;
ALTER FUNCTION public.herbmail_message_get(uuid) OWNER TO postgres;
ALTER FUNCTION public.herbmail_mailbox_stats() OWNER TO postgres;
ALTER FUNCTION public.herbmail_thread_list(integer, timestamptz, uuid, text) OWNER TO postgres;
ALTER FUNCTION public.herbmail_thread_get(uuid, integer) OWNER TO postgres;
ALTER FUNCTION public.herbmail_friend_list(integer, timestamptz, uuid) OWNER TO postgres;

-- anon is revoked as well as PUBLIC: an unauthenticated caller would raise
-- rather than read anything, but a 401 from the grant is the cheaper answer.
REVOKE ALL ON FUNCTION public.herbmail_inbox_list(integer, timestamptz, uuid, text)
    FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_inbox_list(integer, timestamptz, uuid, text)
    TO authenticated;

REVOKE ALL ON FUNCTION public.herbmail_message_get(uuid) FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_message_get(uuid) TO authenticated;

REVOKE ALL ON FUNCTION public.herbmail_mailbox_stats() FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_mailbox_stats() TO authenticated;

REVOKE ALL ON FUNCTION public.herbmail_thread_list(integer, timestamptz, uuid, text)
    FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_list(integer, timestamptz, uuid, text)
    TO authenticated;

REVOKE ALL ON FUNCTION public.herbmail_thread_get(uuid, integer) FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_get(uuid, integer) TO authenticated;

REVOKE ALL ON FUNCTION public.herbmail_friend_list(integer, timestamptz, uuid)
    FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_friend_list(integer, timestamptz, uuid)
    TO authenticated;

-- mail.messages was granted ALL to service_role by the schema init. Nothing
-- uses it: the definer functions run as postgres and do not consult the
-- caller's grants, and the schema is not exposed to PostgREST. It would start
-- mattering the day `mail` is added to PGRST_DB_SCHEMAS, so drop it now.
REVOKE ALL ON mail.messages FROM service_role;

-- 4. ASSERTIONS ----------------------------------------------------------

DO $$
DECLARE
    fn   text;
    rec  record;
BEGIN
    FOR fn IN SELECT unnest(ARRAY[
        'public.herbmail_inbox_list(integer, timestamptz, uuid, text)',
        'public.herbmail_message_get(uuid)',
        'public.herbmail_mailbox_stats()',
        'public.herbmail_thread_list(integer, timestamptz, uuid, text)',
        'public.herbmail_thread_get(uuid, integer)',
        'public.herbmail_friend_list(integer, timestamptz, uuid)'
    ]) LOOP
        SELECT p.prosecdef,
               pg_get_userbyid(p.proowner) AS owner,
               coalesce((SELECT bool_or(cfg IN ('search_path=', 'search_path=""'))
                           FROM unnest(p.proconfig) AS cfg), false) AS pinned
          INTO rec
          FROM pg_proc AS p
         WHERE p.oid = fn::regprocedure;
        IF NOT rec.prosecdef THEN
            RAISE EXCEPTION '% must be SECURITY DEFINER', fn;
        END IF;
        IF rec.owner <> 'postgres' THEN
            RAISE EXCEPTION '% must be owned by postgres, is %', fn, rec.owner;
        END IF;
        IF NOT rec.pinned THEN
            RAISE EXCEPTION '% must pin search_path', fn;
        END IF;
        IF NOT has_function_privilege('authenticated', fn, 'EXECUTE') THEN
            RAISE EXCEPTION '% must be executable by authenticated', fn;
        END IF;
        IF has_function_privilege('anon', fn, 'EXECUTE') THEN
            RAISE EXCEPTION '% must not be executable by anon', fn;
        END IF;
        -- The point of the change: the shared key must not open this door.
        IF has_function_privilege('service_role', fn, 'EXECUTE') THEN
            RAISE EXCEPTION '% must not be executable by service_role', fn;
        END IF;
    END LOOP;

    -- And the parameterised implementations must be reachable by nobody.
    FOR fn IN SELECT unnest(ARRAY[
        'mail.inbox_list(uuid, integer, timestamptz, uuid, text)',
        'mail.message_get(uuid, uuid)',
        'mail.mailbox_stats(uuid)',
        'mail.thread_list(uuid, integer, timestamptz, uuid, text)',
        'mail.thread_get(uuid, uuid, integer)',
        'mail.friend_list(uuid, integer, timestamptz, uuid)'
    ]) LOOP
        IF has_function_privilege('anon', fn, 'EXECUTE')
           OR has_function_privilege('authenticated', fn, 'EXECUTE')
           OR has_function_privilege('service_role', fn, 'EXECUTE') THEN
            RAISE EXCEPTION '% must not be executable by a PostgREST role', fn;
        END IF;
    END LOOP;
END;
$$;

-- migrate:down

DROP FUNCTION IF EXISTS public.herbmail_friend_list(integer, timestamptz, uuid);
DROP FUNCTION IF EXISTS public.herbmail_thread_get(uuid, integer);
DROP FUNCTION IF EXISTS public.herbmail_thread_list(integer, timestamptz, uuid, text);
DROP FUNCTION IF EXISTS public.herbmail_mailbox_stats();
DROP FUNCTION IF EXISTS public.herbmail_message_get(uuid);
DROP FUNCTION IF EXISTS public.herbmail_inbox_list(integer, timestamptz, uuid, text);

ALTER FUNCTION mail.friend_list(uuid, integer, timestamptz, uuid) RENAME TO herbmail_friend_list;
ALTER FUNCTION mail.herbmail_friend_list(uuid, integer, timestamptz, uuid) SET SCHEMA public;

ALTER FUNCTION mail.thread_get(uuid, uuid, integer) RENAME TO herbmail_thread_get;
ALTER FUNCTION mail.herbmail_thread_get(uuid, uuid, integer) SET SCHEMA public;

ALTER FUNCTION mail.thread_list(uuid, integer, timestamptz, uuid, text) RENAME TO herbmail_thread_list;
ALTER FUNCTION mail.herbmail_thread_list(uuid, integer, timestamptz, uuid, text) SET SCHEMA public;

ALTER FUNCTION mail.mailbox_stats(uuid) RENAME TO herbmail_mailbox_stats;
ALTER FUNCTION mail.herbmail_mailbox_stats(uuid) SET SCHEMA public;

ALTER FUNCTION mail.message_get(uuid, uuid) RENAME TO herbmail_message_get;
ALTER FUNCTION mail.herbmail_message_get(uuid, uuid) SET SCHEMA public;

ALTER FUNCTION mail.inbox_list(uuid, integer, timestamptz, uuid, text) RENAME TO herbmail_inbox_list;
ALTER FUNCTION mail.herbmail_inbox_list(uuid, integer, timestamptz, uuid, text) SET SCHEMA public;

GRANT EXECUTE ON FUNCTION public.herbmail_inbox_list(uuid, integer, timestamptz, uuid, text) TO service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_message_get(uuid, uuid) TO service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_mailbox_stats(uuid) TO service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_list(uuid, integer, timestamptz, uuid, text) TO service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_get(uuid, uuid, integer) TO service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_friend_list(uuid, integer, timestamptz, uuid) TO service_role;

GRANT ALL ON mail.messages TO service_role;

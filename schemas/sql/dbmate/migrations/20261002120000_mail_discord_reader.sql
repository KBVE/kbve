-- migrate:up

-- A DISCORD USER CAN LIST THEIR OWN INBOX THROUGH services/mail
--
-- 20260914120000 bound every mail read to auth.uid(), so the only way in is a
-- JWT the user holds. A Discord interaction proves who clicked to Discord, not
-- to Postgres, so the bot path cannot carry one. This opens one narrow door
-- beside the JWT one, and keeps it as small as the feature allows:
--
--   * its own login, mail_discord, held only by services/mail -- not
--     service_role, which a dozen workloads carry
--   * its own schema, so the role never gets USAGE on `mail`
--   * headers only: the body is dropped inside the definer
--   * every call is recorded, including snowflakes that resolve to nobody,
--     because probing is what a leaked password looks like
--
-- Discord ids are public, so whoever holds mail_discord's password can list
-- anyone's subjects and correspondents. Widening this to bodies or replies
-- needs a proof Postgres can verify, not a bigger grant.
--
-- CNPG owns the login and its password (managed.roles in
-- kube/kilobase/manifests/postgres-cluster.yaml). This only makes sure the
-- role exists, without LOGIN, so the grants below have a subject whichever
-- runs first.

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'mail_discord') THEN
        CREATE ROLE mail_discord NOLOGIN;
    END IF;
END $$;

CREATE SCHEMA IF NOT EXISTS mail_discord;
REVOKE ALL ON SCHEMA mail_discord FROM PUBLIC, anon, authenticated, service_role;
GRANT USAGE ON SCHEMA mail_discord TO mail_discord;

CREATE TABLE IF NOT EXISTS mail.discord_reads (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    discord_id   text        NOT NULL,
    user_id      uuid        REFERENCES auth.users (id) ON DELETE CASCADE,
    thread_count integer     NOT NULL,
    read_at      timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS discord_reads_read_at_idx
    ON mail.discord_reads (read_at);

ALTER TABLE mail.discord_reads ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON mail.discord_reads FROM PUBLIC, anon, authenticated, service_role;
-- postgres is not a superuser on the cluster and the definer below runs as it;
-- same reason as mail.messages in 20260914130000.
GRANT SELECT, INSERT ON mail.discord_reads TO postgres;

-- Takes the snowflake, never a user id, so the caller can only ever name a
-- Discord account. An unlinked or malformed id answers the same shape with
-- linked=false, so the bot can say "link your account" rather than "no mail".
CREATE OR REPLACE FUNCTION mail_discord.thread_list(
    p_discord_id text,
    p_limit      integer DEFAULT 10
)
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_user_id  uuid;
    v_username text;
    v_threads  jsonb := '[]'::jsonb;
BEGIN
    IF p_discord_id IS NULL OR p_discord_id !~ '^[0-9]{15,25}$' THEN
        RETURN jsonb_build_object('linked', false, 'address', NULL, 'threads', v_threads);
    END IF;

    SELECT i.user_id
      INTO v_user_id
      FROM auth.identities AS i
     WHERE i.provider = 'discord'
       AND i.provider_id = p_discord_id
     ORDER BY i.created_at DESC NULLS LAST, i.id DESC
     LIMIT 1;

    IF v_user_id IS NOT NULL THEN
        -- 25 is Discord's cap on options in one select menu.
        SELECT coalesce(jsonb_agg(t.thread - 'last_body' ORDER BY t.ord), '[]'::jsonb)
          INTO v_threads
          FROM jsonb_array_elements(
                   mail.thread_list(v_user_id, least(greatest(coalesce(p_limit, 10), 1), 25))
               ) WITH ORDINALITY AS t(thread, ord);

        SELECT u.username INTO v_username
          FROM profile.username AS u
         WHERE u.user_id = v_user_id;
    END IF;

    INSERT INTO mail.discord_reads (discord_id, user_id, thread_count)
    VALUES (p_discord_id, v_user_id, jsonb_array_length(v_threads));

    RETURN jsonb_build_object(
        'linked',  v_user_id IS NOT NULL,
        'address', CASE WHEN v_username ~ '^[a-z0-9_-]{3,63}$'
                        THEN v_username || '@herbmail.com' END,
        'threads', v_threads
    );
END;
$$;

ALTER FUNCTION mail_discord.thread_list(text, integer) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail_discord.thread_list(text, integer)
    FROM PUBLIC, anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION mail_discord.thread_list(text, integer) TO mail_discord;

DO $$
DECLARE
    fn  constant text := 'mail_discord.thread_list(text, integer)';
    rec record;
BEGIN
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
    IF has_function_privilege('anon', fn, 'EXECUTE')
       OR has_function_privilege('authenticated', fn, 'EXECUTE')
       OR has_function_privilege('service_role', fn, 'EXECUTE') THEN
        RAISE EXCEPTION '% must not be executable by a PostgREST role', fn;
    END IF;
    IF has_schema_privilege('mail_discord', 'mail', 'USAGE') THEN
        RAISE EXCEPTION 'mail_discord must not have USAGE on schema mail';
    END IF;
    IF has_table_privilege('mail_discord', 'mail.messages', 'SELECT') THEN
        RAISE EXCEPTION 'mail_discord must not read mail.messages directly';
    END IF;
END;
$$;

-- migrate:down

DROP FUNCTION IF EXISTS mail_discord.thread_list(text, integer);
DROP SCHEMA IF EXISTS mail_discord;
DROP TABLE IF EXISTS mail.discord_reads;
-- The role is left: CNPG owns it once kilobase syncs, and dropping it here
-- would fight that reconcile.

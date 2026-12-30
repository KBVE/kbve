-- The Discord bot's narrow read path: its own role and schema, headers only,
-- every call logged. Discord ids are public, so this must never widen to bodies.

BEGIN;

-- CNPG owns the login and its password; this only makes the grant subject exist.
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
CREATE INDEX IF NOT EXISTS discord_reads_user_id_fkey_idx
    ON mail.discord_reads (user_id);

ALTER TABLE mail.discord_reads ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON mail.discord_reads FROM PUBLIC, anon, authenticated, service_role;
GRANT SELECT, INSERT ON mail.discord_reads TO postgres;

CREATE OR REPLACE FUNCTION mail_discord.thread_list(p_discord_id text, p_limit integer DEFAULT 10)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '5s'
AS $function$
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
$function$;

ALTER FUNCTION mail_discord.thread_list(p_discord_id text, p_limit integer) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail_discord.thread_list(p_discord_id text, p_limit integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mail_discord.thread_list(p_discord_id text, p_limit integer) TO mail_discord;

COMMIT;

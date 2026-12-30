-- migrate:up

-- A lookup that raises leaves its claims out of the token instead of refusing
-- every login (#136 item 8).
CREATE OR REPLACE FUNCTION public.custom_access_token_hook(event jsonb)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_user_id      uuid;
    v_username     text;
    v_owned_guilds jsonb;
    v_claims       jsonb;
    v_now          timestamptz := statement_timestamp();
BEGIN
    -- Round 7 #3: defensive top-level guard. GoTrue always passes an
    -- object, but jsonb_set on NULL / scalar input misbehaves, so
    -- coerce malformed payloads to {} before any work. Catches
    -- manual-invocation footguns + future GoTrue-payload changes.
    IF event IS NULL OR jsonb_typeof(event) <> 'object' THEN
        event := '{}'::jsonb;
    END IF;

    v_claims :=
        CASE
            WHEN jsonb_typeof(event->'claims') = 'object'
                THEN event->'claims'
            ELSE '{}'::jsonb
        END;

    BEGIN
        v_user_id := NULLIF(event->>'user_id', '')::uuid;
    EXCEPTION
        WHEN invalid_text_representation THEN
            RETURN jsonb_set(
                event,
                '{claims}',
                v_claims - 'kbve_username' - 'owned_guilds',
                true
            );
    END;

    IF v_user_id IS NULL THEN
        RETURN jsonb_set(
            event,
            '{claims}',
            v_claims - 'kbve_username' - 'owned_guilds',
            true
        );
    END IF;

    v_claims := v_claims - 'kbve_username' - 'owned_guilds';

    -- GoTrue refuses the login when this hook raises, so a failed lookup costs
    -- the claims and not the session. It runs the hook under a 2 s
    -- statement_timeout, which OTHERS does not catch.
    BEGIN
        SELECT u.username
          INTO v_username
          FROM profile.username AS u
         WHERE u.user_id = v_user_id;

        IF v_username IS NOT NULL THEN
            v_claims := jsonb_set(v_claims, '{kbve_username}', to_jsonb(v_username), true);
        END IF;

        v_owned_guilds := profile.get_discord_owned_guilds_claim(v_user_id, v_now);
        v_claims := jsonb_set(v_claims, '{owned_guilds}', v_owned_guilds, true);
    EXCEPTION
        WHEN query_canceled OR OTHERS THEN
            RAISE WARNING 'custom_access_token_hook: claims left out for %: % %',
                v_user_id, SQLSTATE, SQLERRM;
            v_claims := v_claims - 'kbve_username' - 'owned_guilds';
    END;

    RETURN jsonb_set(event, '{claims}', v_claims, true);
END;
$$;

COMMENT ON FUNCTION public.custom_access_token_hook(jsonb) IS
    'GoTrue access-token hook v2: embeds profile.username as kbve_username and delegates owned_guilds lookup to profile.get_discord_owned_guilds_claim. No external calls. Slim PL/pgSQL orchestration; guild work happens in the SQL helper for planner inlining. A lookup that raises is logged and leaves both claims out; the token is still issued.';

-- migrate:down

CREATE OR REPLACE FUNCTION public.custom_access_token_hook(event jsonb)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_user_id      uuid;
    v_username     text;
    v_owned_guilds jsonb;
    v_claims       jsonb;
    v_now          timestamptz := statement_timestamp();
BEGIN
    -- Round 7 #3: defensive top-level guard. GoTrue always passes an
    -- object, but jsonb_set on NULL / scalar input misbehaves, so
    -- coerce malformed payloads to {} before any work. Catches
    -- manual-invocation footguns + future GoTrue-payload changes.
    IF event IS NULL OR jsonb_typeof(event) <> 'object' THEN
        event := '{}'::jsonb;
    END IF;

    v_claims :=
        CASE
            WHEN jsonb_typeof(event->'claims') = 'object'
                THEN event->'claims'
            ELSE '{}'::jsonb
        END;

    BEGIN
        v_user_id := NULLIF(event->>'user_id', '')::uuid;
    EXCEPTION
        WHEN invalid_text_representation THEN
            RETURN jsonb_set(
                event,
                '{claims}',
                v_claims - 'kbve_username' - 'owned_guilds',
                true
            );
    END;

    IF v_user_id IS NULL THEN
        RETURN jsonb_set(
            event,
            '{claims}',
            v_claims - 'kbve_username' - 'owned_guilds',
            true
        );
    END IF;

    SELECT u.username
      INTO v_username
      FROM profile.username AS u
     WHERE u.user_id = v_user_id;

    IF v_username IS NOT NULL THEN
        v_claims := jsonb_set(v_claims, '{kbve_username}', to_jsonb(v_username), true);
    ELSE
        v_claims := v_claims - 'kbve_username';
    END IF;

    -- Round 7 #2: explicit strip before set, matching the invalid-
    -- user branches above. Visually documents that any inbound
    -- caller-supplied owned_guilds claim is never trusted —
    -- jsonb_set would overwrite anyway, but the explicit strip
    -- makes the security boundary obvious.
    v_claims := v_claims - 'owned_guilds';
    v_owned_guilds := profile.get_discord_owned_guilds_claim(v_user_id, v_now);
    v_claims := jsonb_set(v_claims, '{owned_guilds}', v_owned_guilds, true);

    RETURN jsonb_set(event, '{claims}', v_claims, true);
END;
$$;

COMMENT ON FUNCTION public.custom_access_token_hook(jsonb) IS
    'GoTrue access-token hook v2: embeds profile.username as kbve_username and delegates owned_guilds lookup to profile.get_discord_owned_guilds_claim. No external calls. Slim PL/pgSQL orchestration; guild work happens in the SQL helper for planner inlining.';

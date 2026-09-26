-- migrate:up

-- ===========================================
-- PROFILE: ENSURE A USERNAME EXISTS
--
-- Every game server admits a player by the `kbve_username` claim, and the
-- custom access-token hook can only sign what profile.username already holds.
-- A player who signs in with OAuth and never visits the site therefore arrives
-- nameless: the arpg server refuses the token, or falls back to showing a uuid
-- on a nameplate.
--
-- The discord path already solved this with tracker.ensure_discord_username.
-- This is the same idea without the provider: derive a candidate from whatever
-- identity the user already signed in with, and keep suffixing until one lands.
--
-- There is deliberately no p_username on the proxy. Picking a name is
-- profile.proxy_add_username's job and it is a decision a player makes once;
-- this one is a fallback the client fires when it finds no claim, so it takes
-- no input at all and cannot be used to squat a name.
-- ===========================================

CREATE OR REPLACE FUNCTION profile.username_seed(p_user_id uuid)
RETURNS text
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_meta jsonb;
    v_mail text;
    v_seed text;
BEGIN
    SELECT u.raw_user_meta_data, u.email
    INTO v_meta, v_mail
    FROM auth.users AS u
    WHERE u.id = p_user_id;

    -- The order is how recognisable the result is to the player: the handle
    -- they chose at the provider, then the name they display, then the half of
    -- an email address they would recognise as theirs.
    v_seed := coalesce(
        v_meta->>'user_name',
        v_meta->>'preferred_username',
        v_meta->>'nickname',
        v_meta->>'name',
        v_meta->>'full_name',
        nullif(split_part(coalesce(v_mail, ''), '@', 1), '')
    );

    v_seed := lower(btrim(coalesce(v_seed, '')));
    v_seed := regexp_replace(v_seed, '[^a-z0-9_-]', '', 'g');
    v_seed := btrim(v_seed, '-_');

    RETURN left(v_seed, 24);
END;
$$;

-- Owned by supabase_auth_admin, which is the role that can read auth.users --
-- service_role cannot, and the access-token hook is owned this way for the same
-- reason. What comes back out is a sanitised handle and nothing else about the
-- account, so the only thing this widens is the seed.
ALTER FUNCTION profile.username_seed(uuid) OWNER TO supabase_auth_admin;
REVOKE ALL ON FUNCTION profile.username_seed(uuid) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION profile.username_seed(uuid) TO service_role;


CREATE OR REPLACE FUNCTION profile.service_ensure_username(
    p_user_id uuid,
    p_base    text DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_existing  text;
    v_base      text;
    v_candidate text;
    v_attempt   int := 0;
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'service_ensure_username: p_user_id cannot be NULL'
            USING ERRCODE = '22004';
    END IF;

    SELECT u.username INTO v_existing
    FROM profile.username AS u
    WHERE u.user_id = p_user_id;

    IF v_existing IS NOT NULL THEN
        RETURN jsonb_build_object('username', v_existing, 'created', false);
    END IF;

    v_base := coalesce(nullif(btrim(coalesce(p_base, '')), ''), profile.username_seed(p_user_id));
    v_base := btrim(regexp_replace(lower(coalesce(v_base, '')), '[^a-z0-9_-]', '', 'g'), '-_');

    IF char_length(v_base) < 3 THEN
        v_base := 'player' || substr(md5(p_user_id::text), 1, 6);
    END IF;
    v_base := left(v_base, 24);

    LOOP
        v_attempt := v_attempt + 1;

        IF v_attempt = 1 THEN
            v_candidate := v_base;
        ELSE
            v_candidate := v_base || '-' || substr(md5(random()::text || clock_timestamp()::text), 1, 4);
        END IF;

        BEGIN
            PERFORM profile.service_add_username(p_user_id, v_candidate);
            RETURN jsonb_build_object('username', v_candidate, 'created', true);
        EXCEPTION
            WHEN unique_violation THEN
                -- Either the name went to somebody else between the check and
                -- the insert, or this user was given one by a concurrent call.
                -- The second is a success, so look before retrying.
                SELECT u.username INTO v_existing
                FROM profile.username AS u
                WHERE u.user_id = p_user_id;

                IF v_existing IS NOT NULL THEN
                    RETURN jsonb_build_object('username', v_existing, 'created', false);
                END IF;

                IF v_attempt >= 8 THEN
                    RAISE;
                END IF;
            WHEN OTHERS THEN
                -- A seed can be banned, reserved or otherwise unusable, and
                -- suffixing a banned word leaves it banned. Fall back to a
                -- name derived from the user id, which no rule matches.
                IF v_attempt >= 8 THEN
                    RAISE;
                END IF;
                v_base := 'player' || substr(md5(p_user_id::text || v_attempt::text), 1, 6);
        END;
    END LOOP;
END;
$$;

REVOKE ALL ON FUNCTION profile.service_ensure_username(uuid, text)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION profile.service_ensure_username(uuid, text) TO service_role;
ALTER FUNCTION profile.service_ensure_username(uuid, text) OWNER TO service_role;


CREATE OR REPLACE FUNCTION profile.proxy_ensure_username()
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_user_id uuid;
BEGIN
    v_user_id := (SELECT auth.uid());

    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'Not authenticated'
            USING ERRCODE = '28000';
    END IF;

    RETURN profile.service_ensure_username(v_user_id, NULL);
END;
$$;

REVOKE ALL ON FUNCTION profile.proxy_ensure_username() FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile.proxy_ensure_username() TO authenticated, service_role;
ALTER FUNCTION profile.proxy_ensure_username() OWNER TO service_role;


DO $$
BEGIN
    PERFORM set_config('search_path', '', true);

    IF has_function_privilege('anon', 'profile.proxy_ensure_username()', 'EXECUTE')
       OR has_function_privilege('public', 'profile.proxy_ensure_username()', 'EXECUTE') THEN
        RAISE EXCEPTION 'profile: proxy_ensure_username() must not be callable by anon/public.';
    END IF;

    IF NOT has_function_privilege('authenticated', 'profile.proxy_ensure_username()', 'EXECUTE') THEN
        RAISE EXCEPTION 'profile: proxy_ensure_username() must be callable by authenticated.';
    END IF;

    IF has_function_privilege('authenticated', 'profile.service_ensure_username(uuid, text)', 'EXECUTE')
       OR has_function_privilege('anon', 'profile.service_ensure_username(uuid, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'profile: service_ensure_username(uuid, text) is service_role only.';
    END IF;
END;
$$ LANGUAGE plpgsql;

-- migrate:down

DROP FUNCTION IF EXISTS profile.proxy_ensure_username();
DROP FUNCTION IF EXISTS profile.service_ensure_username(uuid, text);
DROP FUNCTION IF EXISTS profile.username_seed(uuid);

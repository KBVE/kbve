-- ============================================================
-- Minimal profile schema stub for local migration testing.
--
-- Production has a full profile schema (managed pre-dbmate, see
-- packages/data/sql/schema/profile/). The forum username gate
-- migration references profile.username; the ensure-username
-- migration calls the claim path around it. This stub provides just
-- enough of both for those migrations to succeed locally, mirroring
-- packages/data/sql/schema/profile/username.sql.
-- ============================================================

CREATE SCHEMA IF NOT EXISTS profile;

CREATE TABLE IF NOT EXISTS profile.username (
    user_id  UUID PRIMARY KEY REFERENCES auth.users(id) ON DELETE CASCADE,
    username TEXT NOT NULL UNIQUE
);

GRANT USAGE ON SCHEMA profile TO service_role, authenticated;

-- Per-table, not schema-wide: later migrations assert that service_role has no
-- direct SELECT on the tables they add and reach only through their own RPCs.
GRANT ALL ON TABLE profile.username TO service_role;

CREATE TABLE IF NOT EXISTS profile.username_banlist (
    id          bigserial PRIMARY KEY,
    pattern     text NOT NULL UNIQUE,
    description text,
    category    text NOT NULL DEFAULT 'reserved',
    is_active   boolean NOT NULL DEFAULT TRUE
);

INSERT INTO profile.username_banlist (pattern, description, category)
VALUES
    ('fuck',  'Generic profanity',            'profanity'),
    ('admin', 'Reserved administrative term', 'reserved'),
    ('staff', 'Reserved staff term',          'reserved')
ON CONFLICT (pattern) DO NOTHING;

GRANT ALL ON TABLE profile.username_banlist TO service_role;
GRANT USAGE, SELECT ON SEQUENCE profile.username_banlist_id_seq TO service_role;

CREATE OR REPLACE FUNCTION profile.ensure_username_not_banned(p_username text)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_pattern text;
BEGIN
    SELECT b.pattern INTO v_pattern
    FROM profile.username_banlist AS b
    WHERE b.is_active AND p_username ~ b.pattern
    LIMIT 1;

    IF v_pattern IS NOT NULL THEN
        RAISE EXCEPTION 'Username is not allowed' USING ERRCODE = '22023';
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION profile.normalize_username(p_username text)
RETURNS text
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_normalized text;
BEGIN
    IF p_username IS NULL THEN
        RAISE EXCEPTION 'Username cannot be NULL' USING ERRCODE = '22004';
    END IF;

    v_normalized := lower(btrim(p_username) COLLATE "C");

    IF char_length(v_normalized) < 3 OR char_length(v_normalized) > 63
       OR v_normalized !~ '^[a-z0-9_-]+$'
       OR v_normalized LIKE 'xn--%' THEN
        RAISE EXCEPTION 'Username is not valid' USING ERRCODE = '22023';
    END IF;

    PERFORM profile.ensure_username_not_banned(v_normalized);

    RETURN v_normalized;
END;
$$;

CREATE OR REPLACE FUNCTION profile.service_add_username(p_user_id uuid, p_username text)
RETURNS profile.username
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_row       profile.username;
    v_canonical text;
BEGIN
    v_canonical := profile.normalize_username(p_username);

    PERFORM pg_advisory_xact_lock(hashtext(v_canonical));

    IF EXISTS (SELECT 1 FROM profile.username AS u WHERE u.user_id = p_user_id) THEN
        RAISE EXCEPTION 'User % already has a username', p_user_id
            USING ERRCODE = 'unique_violation';
    END IF;

    INSERT INTO profile.username (user_id, username)
    VALUES (p_user_id, v_canonical)
    RETURNING * INTO v_row;

    RETURN v_row;
END;
$$;

CREATE OR REPLACE FUNCTION profile.get_username_by_id(p_user_id uuid)
RETURNS text
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_username text;
BEGIN
    SELECT u.username INTO v_username
    FROM profile.username AS u
    WHERE u.user_id = p_user_id;

    RETURN v_username;
END;
$$;

ALTER FUNCTION profile.ensure_username_not_banned(text) OWNER TO service_role;
ALTER FUNCTION profile.normalize_username(text)        OWNER TO service_role;
ALTER FUNCTION profile.service_add_username(uuid, text) OWNER TO service_role;
ALTER FUNCTION profile.get_username_by_id(uuid)        OWNER TO service_role;

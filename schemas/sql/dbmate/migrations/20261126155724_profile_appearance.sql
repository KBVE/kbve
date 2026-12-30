-- migrate:up

-- ===========================================
-- PROFILE: APPEARANCE
--
-- How a member's page at kbve.com/@{username} looks: an Unsplash photo id,
-- bio, status, two hex colours and up to five links to their accounts on
-- known sites, each a kind and a handle. One row per
-- member, mirroring kbve.profile.v1.ProfileAppearance field for field
-- (ProfileColors.accent / .backdrop are accent_color / backdrop_color).
--
-- Every limit the proto writes on a field is a CHECK here, so nothing the
-- page renders can be a URL or CSS of the member's choosing: the photo URL
-- is built from its id, a link's URL from its kind and handle, colours are
-- #rrggbb, and text carries no invisible or direction-changing characters. Writes go only through service_set_appearance, called by the
-- profile service with the id it took from the caller's token.
--
-- Source of truth: schemas/proto/kbve/profile/v1/profile_appearance.proto
-- Mirror: schemas/sql/schema/profile/profile_appearance.sql
-- ===========================================

-- Plain text a member writes: no control, format, bidi, zero-width, tag or
-- blank-looking filler characters (Unicode's Cc and Cf plus the fillers,
-- spelled out rather than [[:cntrl:]], whose meaning follows the locale), at
-- least one character that is neither a space nor a mark, and no run of five
-- marks, which stacks over the lines nearby. The mark class is Unicode 17's
-- \p{M}, frozen here so the CHECK stays immutable.
CREATE OR REPLACE FUNCTION profile.appearance_text_ok(p_text text, p_max integer)
RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT char_length(p_text) BETWEEN 1 AND p_max
       AND p_text !~ '[\u0001-\u001f\u007f-\u009f\u00ad\u0600-\u0605\u061c\u06dd\u070f\u0890-\u0891\u08e2\u115f\u1160\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\u2800\u3164\ufeff\uffa0\ufff0-\ufffc\U000110bd\U000110cd\U00013430-\U0001343f\U00016fe4\U0001bca0-\U0001bca3\U0001d159\U0001d173-\U0001d17a\U000e0000-\U000e00ff\U000e01f0-\U000e0fff]'
       AND p_text ~ ('[^ \u00a0\u1680\u2000-\u200a\u202f\u205f\u3000' || k.marks || ']')
       AND p_text !~ ('[' || k.marks || ']{5}')
      FROM (VALUES ('\u0300-\u036f\u0483-\u0489\u0591-\u05bd\u05bf\u05c1-\u05c2\u05c4-\u05c5\u05c7\u0610-\u061a\u064b-\u065f\u0670\u06d6-\u06dc\u06df-\u06e4\u06e7-\u06e8\u06ea-\u06ed\u0711\u0730-\u074a\u07a6-\u07b0\u07eb-\u07f3\u07fd\u0816-\u0819\u081b-\u0823\u0825-\u0827\u0829-\u082d\u0859-\u085b\u0897-\u089f\u08ca-\u08e1\u08e3-\u0903\u093a-\u093c\u093e-\u094f\u0951-\u0957\u0962-\u0963\u0981-\u0983\u09bc\u09be-\u09c4\u09c7-\u09c8\u09cb-\u09cd\u09d7\u09e2-\u09e3\u09fe\u0a01-\u0a03\u0a3c\u0a3e-\u0a42\u0a47-\u0a48\u0a4b-\u0a4d\u0a51\u0a70-\u0a71\u0a75\u0a81-\u0a83\u0abc\u0abe-\u0ac5\u0ac7-\u0ac9\u0acb-\u0acd\u0ae2-\u0ae3\u0afa-\u0aff\u0b01-\u0b03\u0b3c\u0b3e-\u0b44\u0b47-\u0b48\u0b4b-\u0b4d\u0b55-\u0b57\u0b62-\u0b63\u0b82\u0bbe-\u0bc2\u0bc6-\u0bc8\u0bca-\u0bcd\u0bd7\u0c00-\u0c04\u0c3c\u0c3e-\u0c44\u0c46-\u0c48\u0c4a-\u0c4d\u0c55-\u0c56\u0c62-\u0c63\u0c81-\u0c83\u0cbc\u0cbe-\u0cc4\u0cc6-\u0cc8\u0cca-\u0ccd\u0cd5-\u0cd6\u0ce2-\u0ce3\u0cf3\u0d00-\u0d03\u0d3b-\u0d3c\u0d3e-\u0d44\u0d46-\u0d48\u0d4a-\u0d4d\u0d57\u0d62-\u0d63\u0d81-\u0d83\u0dca\u0dcf-\u0dd4\u0dd6\u0dd8-\u0ddf\u0df2-\u0df3\u0e31\u0e34-\u0e3a\u0e47-\u0e4e\u0eb1\u0eb4-\u0ebc\u0ec8-\u0ece\u0f18-\u0f19\u0f35\u0f37\u0f39\u0f3e-\u0f3f\u0f71-\u0f84\u0f86-\u0f87\u0f8d-\u0f97\u0f99-\u0fbc\u0fc6\u102b-\u103e\u1056-\u1059\u105e-\u1060\u1062-\u1064\u1067-\u106d\u1071-\u1074\u1082-\u108d\u108f\u109a-\u109d\u135d-\u135f\u1712-\u1715\u1732-\u1734\u1752-\u1753\u1772-\u1773\u17b4-\u17d3\u17dd\u180b-\u180d\u180f\u1885-\u1886\u18a9\u1920-\u192b\u1930-\u193b\u1a17-\u1a1b\u1a55-\u1a5e\u1a60-\u1a7c\u1a7f\u1ab0-\u1add\u1ae0-\u1aeb\u1b00-\u1b04\u1b34-\u1b44\u1b6b-\u1b73\u1b80-\u1b82\u1ba1-\u1bad\u1be6-\u1bf3\u1c24-\u1c37\u1cd0-\u1cd2\u1cd4-\u1ce8\u1ced\u1cf4\u1cf7-\u1cf9\u1dc0-\u1dff\u20d0-\u20f0\u2cef-\u2cf1\u2d7f\u2de0-\u2dff\u302a-\u302f\u3099-\u309a\ua66f-\ua672\ua674-\ua67d\ua69e-\ua69f\ua6f0-\ua6f1\ua802\ua806\ua80b\ua823-\ua827\ua82c\ua880-\ua881\ua8b4-\ua8c5\ua8e0-\ua8f1\ua8ff\ua926-\ua92d\ua947-\ua953\ua980-\ua983\ua9b3-\ua9c0\ua9e5\uaa29-\uaa36\uaa43\uaa4c-\uaa4d\uaa7b-\uaa7d\uaab0\uaab2-\uaab4\uaab7-\uaab8\uaabe-\uaabf\uaac1\uaaeb-\uaaef\uaaf5-\uaaf6\uabe3-\uabea\uabec-\uabed\ufb1e\ufe00-\ufe0f\ufe20-\ufe2f\U000101fd\U000102e0\U00010376-\U0001037a\U00010a01-\U00010a03\U00010a05-\U00010a06\U00010a0c-\U00010a0f\U00010a38-\U00010a3a\U00010a3f\U00010ae5-\U00010ae6\U00010d24-\U00010d27\U00010d69-\U00010d6d\U00010eab-\U00010eac\U00010efa-\U00010eff\U00010f46-\U00010f50\U00010f82-\U00010f85\U00011000-\U00011002\U00011038-\U00011046\U00011070\U00011073-\U00011074\U0001107f-\U00011082\U000110b0-\U000110ba\U000110c2\U00011100-\U00011102\U00011127-\U00011134\U00011145-\U00011146\U00011173\U00011180-\U00011182\U000111b3-\U000111c0\U000111c9-\U000111cc\U000111ce-\U000111cf\U0001122c-\U00011237\U0001123e\U00011241\U000112df-\U000112ea\U00011300-\U00011303\U0001133b-\U0001133c\U0001133e-\U00011344\U00011347-\U00011348\U0001134b-\U0001134d\U00011357\U00011362-\U00011363\U00011366-\U0001136c\U00011370-\U00011374\U000113b8-\U000113c0\U000113c2\U000113c5\U000113c7-\U000113ca\U000113cc-\U000113d0\U000113d2\U000113e1-\U000113e2\U00011435-\U00011446\U0001145e\U000114b0-\U000114c3\U000115af-\U000115b5\U000115b8-\U000115c0\U000115dc-\U000115dd\U00011630-\U00011640\U000116ab-\U000116b7\U0001171d-\U0001172b\U0001182c-\U0001183a\U00011930-\U00011935\U00011937-\U00011938\U0001193b-\U0001193e\U00011940\U00011942-\U00011943\U000119d1-\U000119d7\U000119da-\U000119e0\U000119e4\U00011a01-\U00011a0a\U00011a33-\U00011a39\U00011a3b-\U00011a3e\U00011a47\U00011a51-\U00011a5b\U00011a8a-\U00011a99\U00011b60-\U00011b67\U00011c2f-\U00011c36\U00011c38-\U00011c3f\U00011c92-\U00011ca7\U00011ca9-\U00011cb6\U00011d31-\U00011d36\U00011d3a\U00011d3c-\U00011d3d\U00011d3f-\U00011d45\U00011d47\U00011d8a-\U00011d8e\U00011d90-\U00011d91\U00011d93-\U00011d97\U00011ef3-\U00011ef6\U00011f00-\U00011f01\U00011f03\U00011f34-\U00011f3a\U00011f3e-\U00011f42\U00011f5a\U00013440\U00013447-\U00013455\U0001611e-\U0001612f\U00016af0-\U00016af4\U00016b30-\U00016b36\U00016f4f\U00016f51-\U00016f87\U00016f8f-\U00016f92\U00016fe4\U00016ff0-\U00016ff1\U0001bc9d-\U0001bc9e\U0001cf00-\U0001cf2d\U0001cf30-\U0001cf46\U0001d165-\U0001d169\U0001d16d-\U0001d172\U0001d17b-\U0001d182\U0001d185-\U0001d18b\U0001d1aa-\U0001d1ad\U0001d242-\U0001d244\U0001da00-\U0001da36\U0001da3b-\U0001da6c\U0001da75\U0001da84\U0001da9b-\U0001da9f\U0001daa1-\U0001daaf\U0001e000-\U0001e006\U0001e008-\U0001e018\U0001e01b-\U0001e021\U0001e023-\U0001e024\U0001e026-\U0001e02a\U0001e08f\U0001e130-\U0001e136\U0001e2ae\U0001e2ec-\U0001e2ef\U0001e4ec-\U0001e4ef\U0001e5ee-\U0001e5ef\U0001e6e3\U0001e6e6\U0001e6ee-\U0001e6ef\U0001e6f5\U0001e8d0-\U0001e8d6\U0001e944-\U0001e94a\U000e0100-\U000e01ef')) AS k(marks);
$$;

-- A member gives a handle; the page builds the URL from kind and handle, so
-- nothing typed here is ever a link target. Each pattern is the proto's.
CREATE OR REPLACE FUNCTION profile.appearance_handle_ok(p_kind text, p_handle text)
RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT coalesce(CASE p_kind
        WHEN 'github'  THEN p_handle ~ '^[a-z0-9]([a-z0-9-]{0,37}[a-z0-9])?$'
        WHEN 'x'       THEN p_handle ~ '^[a-z0-9_]{1,15}$'
        WHEN 'bluesky' THEN char_length(p_handle) <= 253
                        AND p_handle ~ '^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$'
                        AND p_handle !~ '(^|\.)xn--'
        WHEN 'youtube' THEN p_handle ~ '^[a-z0-9._-]{3,30}$'
        WHEN 'twitch'  THEN p_handle ~ '^[a-z0-9_]{4,25}$'
        WHEN 'steam'   THEN p_handle ~ '^[a-z0-9_-]{2,32}$'
        WHEN 'itch'    THEN p_handle ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'
                        AND p_handle NOT IN ('www', 'api')
                        AND p_handle !~ '^xn--'
        ELSE false
    END, false);
$$;

-- One link: exactly kind and handle, both strings. The CASE keeps the key
-- and field reads behind the object test, so a non-object element is refused
-- rather than raising inside jsonb_object_keys.
CREATE OR REPLACE FUNCTION profile.appearance_link_ok(p_link jsonb)
RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT CASE
        WHEN jsonb_typeof(p_link) IS DISTINCT FROM 'object' THEN false
        WHEN (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(p_link) AS k)
             IS DISTINCT FROM ARRAY['handle', 'kind'] THEN false
        WHEN jsonb_typeof(p_link -> 'kind')   <> 'string'
          OR jsonb_typeof(p_link -> 'handle') <> 'string' THEN false
        ELSE profile.appearance_handle_ok(p_link ->> 'kind', p_link ->> 'handle')
    END;
$$;

CREATE OR REPLACE FUNCTION profile.appearance_links_valid(p_links jsonb)
RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    -- CASE, not AND: Postgres does not promise to evaluate AND left to right,
    -- and the length and element reads raise on a non-array.
    SELECT CASE
        WHEN jsonb_typeof(p_links) IS DISTINCT FROM 'array' THEN false
        WHEN jsonb_array_length(p_links) > 5 THEN false
        WHEN EXISTS (
            SELECT 1
              FROM jsonb_array_elements(p_links) AS item(value)
             WHERE NOT profile.appearance_link_ok(item.value)
        ) THEN false
        ELSE (SELECT count(DISTINCT item.value ->> 'kind') = count(*)
                FROM jsonb_array_elements(p_links) AS item(value))
    END;
$$;

CREATE TABLE profile.appearance (
    user_id         uuid PRIMARY KEY REFERENCES auth.users(id) ON DELETE CASCADE,
    banner_photo_id text,
    bio             text,
    status          text,
    accent_color    text,
    backdrop_color  text,
    links           jsonb NOT NULL DEFAULT '[]'::jsonb,
    updated_at      timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT appearance_banner_chk
        CHECK (banner_photo_id ~ '^[0-9]{10,16}-[0-9a-f]{10,16}$'),

    CONSTRAINT appearance_bio_chk
        CHECK (profile.appearance_text_ok(bio, 160)),

    CONSTRAINT appearance_status_chk
        CHECK (profile.appearance_text_ok(status, 80)),

    CONSTRAINT appearance_accent_chk
        CHECK (accent_color ~ '^#[0-9a-f]{6}$'),

    CONSTRAINT appearance_backdrop_chk
        CHECK (backdrop_color ~ '^#[0-9a-f]{6}$'),

    CONSTRAINT appearance_links_chk
        CHECK (profile.appearance_links_valid(links))
);

-- Owned by postgres because the service_* functions are, and a definer
-- function has only its owner's privileges.
ALTER TABLE profile.appearance OWNER TO postgres;
ALTER FUNCTION profile.appearance_text_ok(text, integer) OWNER TO postgres;
ALTER FUNCTION profile.appearance_handle_ok(text, text) OWNER TO postgres;
ALTER FUNCTION profile.appearance_link_ok(jsonb) OWNER TO postgres;
ALTER FUNCTION profile.appearance_links_valid(jsonb) OWNER TO postgres;

-- No policies: no client role reads or writes this table directly. The page
-- reads it through the profile service, which holds service_role.
ALTER TABLE profile.appearance ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON TABLE profile.appearance FROM PUBLIC, anon, authenticated;

-- A row as kbve.profile.v1.ProfileAppearance: colours under colors, unset
-- fields left out rather than null.
CREATE OR REPLACE FUNCTION profile.appearance_json(p_row profile.appearance)
RETURNS jsonb
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT jsonb_strip_nulls(jsonb_build_object(
        'user_id',         p_row.user_id,
        'banner_photo_id', p_row.banner_photo_id,
        'bio',             p_row.bio,
        'status',          p_row.status,
        'colors',          CASE WHEN p_row.accent_color IS NOT NULL OR p_row.backdrop_color IS NOT NULL
                                THEN jsonb_build_object('accent', p_row.accent_color, 'backdrop', p_row.backdrop_color)
                           END,
        'links',           p_row.links,
        'updated_at',      p_row.updated_at
    ));
$$;

ALTER FUNCTION profile.appearance_json(profile.appearance) OWNER TO postgres;

CREATE OR REPLACE FUNCTION profile.service_get_appearance(p_user_id uuid)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT profile.appearance_json(a) FROM profile.appearance AS a WHERE a.user_id = p_user_id;
$$;

-- The whole appearance is replaced, as SetProfileAppearanceRequest says. A
-- value the CHECKs refuse raises check_violation, which the service turns
-- into a field error.
CREATE OR REPLACE FUNCTION profile.service_set_appearance(
    p_user_id         uuid,
    p_banner_photo_id text,
    p_bio             text,
    p_status          text,
    p_accent_color    text,
    p_backdrop_color  text,
    p_links           jsonb
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_row profile.appearance;
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user id required' USING ERRCODE = 'invalid_parameter_value';
    END IF;

    INSERT INTO profile.appearance AS a (
        user_id, banner_photo_id, bio, status,
        accent_color, backdrop_color, links, updated_at
    )
    VALUES (
        p_user_id, p_banner_photo_id, p_bio, p_status,
        p_accent_color, p_backdrop_color, coalesce(p_links, '[]'::jsonb), now()
    )
    ON CONFLICT (user_id) DO UPDATE
       SET banner_photo_id = EXCLUDED.banner_photo_id,
           bio             = EXCLUDED.bio,
           status          = EXCLUDED.status,
           accent_color    = EXCLUDED.accent_color,
           backdrop_color  = EXCLUDED.backdrop_color,
           links           = EXCLUDED.links,
           updated_at      = now()
    RETURNING a.* INTO v_row;

    RETURN profile.appearance_json(v_row);
END;
$$;

ALTER FUNCTION profile.service_get_appearance(uuid) OWNER TO postgres;
ALTER FUNCTION profile.service_set_appearance(uuid, text, text, text, text, text, jsonb) OWNER TO postgres;

REVOKE ALL ON FUNCTION profile.appearance_text_ok(text, integer) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.appearance_handle_ok(text, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.appearance_link_ok(jsonb) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.appearance_links_valid(jsonb) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.appearance_json(profile.appearance) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_get_appearance(uuid) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_set_appearance(uuid, text, text, text, text, text, jsonb) FROM PUBLIC, anon, authenticated;

GRANT EXECUTE ON FUNCTION profile.service_get_appearance(uuid) TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_set_appearance(uuid, text, text, text, text, text, jsonb) TO service_role;

DO $$
DECLARE
    r    text;
    p    text;
    fn   text;
BEGIN
    FOREACH r IN ARRAY ARRAY['anon', 'authenticated'] LOOP
        FOREACH p IN ARRAY ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'] LOOP
            IF has_table_privilege(r, 'profile.appearance', p) THEN
                RAISE EXCEPTION 'profile.appearance grants % to %', p, r;
            END IF;
        END LOOP;
        FOREACH p IN ARRAY ARRAY['SELECT', 'INSERT', 'UPDATE', 'REFERENCES'] LOOP
            IF has_any_column_privilege(r, 'profile.appearance', p) THEN
                RAISE EXCEPTION 'profile.appearance grants column % to %', p, r;
            END IF;
        END LOOP;
    END LOOP;

    FOREACH fn IN ARRAY ARRAY[
        'profile.appearance_text_ok(text, integer)',
        'profile.appearance_handle_ok(text, text)',
        'profile.appearance_link_ok(jsonb)',
        'profile.appearance_links_valid(jsonb)',
        'profile.appearance_json(profile.appearance)',
        'profile.service_get_appearance(uuid)',
        'profile.service_set_appearance(uuid, text, text, text, text, text, jsonb)'
    ] LOOP
        IF has_function_privilege('anon', fn, 'EXECUTE')
           OR has_function_privilege('authenticated', fn, 'EXECUTE') THEN
            RAISE EXCEPTION '% is executable by a client role', fn;
        END IF;
        IF (SELECT pg_get_userbyid(proowner) FROM pg_proc WHERE oid = fn::regprocedure) <> 'postgres' THEN
            RAISE EXCEPTION '% is not owned by postgres', fn;
        END IF;
        IF NOT coalesce((SELECT 'search_path=""' = ANY (proconfig) FROM pg_proc WHERE oid = fn::regprocedure), false) THEN
            RAISE EXCEPTION '% does not pin an empty search_path', fn;
        END IF;
    END LOOP;

    IF NOT (SELECT bool_and(prosecdef) FROM pg_proc
             WHERE oid IN ('profile.service_get_appearance(uuid)'::regprocedure,
                           'profile.service_set_appearance(uuid, text, text, text, text, text, jsonb)'::regprocedure)) THEN
        RAISE EXCEPTION 'a profile.appearance service function is not SECURITY DEFINER';
    END IF;
    IF (SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'profile.appearance'::regclass) <> 'postgres' THEN
        RAISE EXCEPTION 'profile.appearance is not owned by postgres';
    END IF;
    IF NOT has_function_privilege('service_role', 'profile.service_set_appearance(uuid, text, text, text, text, text, jsonb)', 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'profile.service_get_appearance(uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'service_role cannot execute the profile.appearance functions';
    END IF;
END $$;

-- migrate:down

DROP FUNCTION IF EXISTS profile.service_set_appearance(uuid, text, text, text, text, text, jsonb);
DROP FUNCTION IF EXISTS profile.service_get_appearance(uuid);
DROP FUNCTION IF EXISTS profile.appearance_json(profile.appearance);
DROP TABLE IF EXISTS profile.appearance;
DROP FUNCTION IF EXISTS profile.appearance_links_valid(jsonb);
DROP FUNCTION IF EXISTS profile.appearance_link_ok(jsonb);
DROP FUNCTION IF EXISTS profile.appearance_handle_ok(text, text);
DROP FUNCTION IF EXISTS profile.appearance_text_ok(text, integer);

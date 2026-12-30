-- migrate:up

-- The profiles a sitemap lists: a bio, status or link of the member's own, a
-- forum profile or a RentEarth character, the page's own test for `index`,
-- less members under an active forum ban. Newest first; names only.

CREATE OR REPLACE FUNCTION profile.service_sitemap_usernames(p_limit integer DEFAULT 50000)
RETURNS TABLE (username text, lastmod timestamptz)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    -- plpgsql so the body binds at call time: the schema/ mirrors carry no rentearth.
    RETURN QUERY
    SELECT u.username::text,
           GREATEST(a.updated_at, f.last_active_at, f.joined_forum_at, c.created_at)
      FROM profile.username u
      LEFT JOIN profile.appearance a ON a.user_id = u.user_id
      LEFT JOIN forum.forum_user_profiles f ON f.user_id = u.user_id
      LEFT JOIN LATERAL (
            SELECT max(ch.created_at) AS created_at
              FROM rentearth."character" ch
             WHERE ch.user_id = u.user_id
      ) c ON true
     WHERE NOT (coalesce(f.is_banned, false)
                AND (f.ban_expires_at IS NULL OR f.ban_expires_at > now()))
       AND (   a.bio IS NOT NULL
            OR a.status IS NOT NULL
            OR jsonb_array_length(coalesce(a.links, '[]'::jsonb)) > 0
            OR f.user_id IS NOT NULL
            OR c.created_at IS NOT NULL)
     ORDER BY 2 DESC, 1
     LIMIT least(greatest(coalesce(p_limit, 50000), 0), 50000);
END;
$$;

ALTER FUNCTION profile.service_sitemap_usernames(integer) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile.service_sitemap_usernames(integer) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION profile.service_sitemap_usernames(integer) TO service_role;

DO $$
DECLARE
    fn regprocedure := 'profile.service_sitemap_usernames(integer)'::regprocedure;
BEGIN
    IF has_function_privilege('anon', fn, 'EXECUTE')
       OR has_function_privilege('authenticated', fn, 'EXECUTE') THEN
        RAISE EXCEPTION '% is executable by a client role', fn;
    END IF;
    IF NOT has_function_privilege('service_role', fn, 'EXECUTE') THEN
        RAISE EXCEPTION 'service_role cannot execute %', fn;
    END IF;
    IF (SELECT pg_get_userbyid(proowner) FROM pg_proc WHERE oid = fn) <> 'postgres' THEN
        RAISE EXCEPTION '% is not owned by postgres', fn;
    END IF;
    IF NOT (SELECT prosecdef FROM pg_proc WHERE oid = fn) THEN
        RAISE EXCEPTION '% is not SECURITY DEFINER', fn;
    END IF;
    IF NOT coalesce((SELECT 'search_path=""' = ANY (proconfig) FROM pg_proc WHERE oid = fn), false) THEN
        RAISE EXCEPTION '% does not pin an empty search_path', fn;
    END IF;
    PERFORM count(*) FROM profile.service_sitemap_usernames(1);
END $$;

-- migrate:down

DROP FUNCTION IF EXISTS profile.service_sitemap_usernames(integer);

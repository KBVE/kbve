-- migrate:up

-- kbve-profile reads only these three (#180).
DROP FUNCTION rentearth.get_characters_for_profile(uuid);

CREATE FUNCTION rentearth.get_characters_for_profile(p_user_id uuid)
    RETURNS TABLE(first_name text, level integer, last_login_at timestamp with time zone)
    LANGUAGE sql STABLE SECURITY DEFINER
    SET search_path TO ''
AS $$
    SELECT c.first_name, c.level, cs.last_login_at
    FROM rentearth.character c
    LEFT JOIN rentearth.character_stats cs ON cs.character_id = c.id
    WHERE c.user_id = p_user_id
    ORDER BY c.slot;
$$;

ALTER FUNCTION rentearth.get_characters_for_profile(uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION rentearth.get_characters_for_profile(uuid) FROM PUBLIC, anon, authenticated;
COMMENT ON FUNCTION rentearth.get_characters_for_profile(uuid) IS 'Character names and levels for the public KBVE.com profile.';

-- migrate:down

DROP FUNCTION rentearth.get_characters_for_profile(uuid);

CREATE FUNCTION rentearth.get_characters_for_profile(p_user_id uuid) RETURNS TABLE(id uuid, slot smallint, first_name text, visual_type integer, archetype_flags bigint, level integer, experience bigint, gold bigint, current_zone text, health_current integer, health_max integer, last_login_at timestamp with time zone, total_playtime_seconds bigint, created_at timestamp with time zone)
    LANGUAGE sql STABLE SECURITY DEFINER
    SET search_path TO ''
    AS $$
    SELECT
        c.id,
        c.slot,
        c.first_name,
        c.visual_type,
        c.archetype_flags,
        c.level,
        c.experience,
        COALESCE(i.gold, 0)::bigint AS gold,
        COALESCE(cs.current_zone, 'starting_area') AS current_zone,
        COALESCE(cs.health_current, 100) AS health_current,
        COALESCE(cs.health_max, 100) AS health_max,
        cs.last_login_at,
        EXTRACT(EPOCH FROM COALESCE(cs.total_playtime, INTERVAL '0 seconds'))::bigint AS total_playtime_seconds,
        c.created_at
    FROM rentearth.character c
    LEFT JOIN rentearth.character_stats cs ON cs.character_id = c.id
    LEFT JOIN rentearth.inventory i ON i.character_id = c.id
    WHERE c.user_id = p_user_id
    ORDER BY c.slot;
$$;

ALTER FUNCTION rentearth.get_characters_for_profile(uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION rentearth.get_characters_for_profile(uuid) FROM PUBLIC, anon, authenticated;
COMMENT ON FUNCTION rentearth.get_characters_for_profile(p_user_id uuid) IS 'Get character summaries for KBVE.com profile caching. Returns flat table for easy Rust deserialization.';

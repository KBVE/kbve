-- Mirror of dbmate/migrations/20261128194543_firewall_schema_init.sql (up).
-- Depends on: schema/staff (staff.members).

-- The strongest ban in force on a subject for a surface, global ones included;
-- an address matches a ban on any range holding it.
CREATE OR REPLACE FUNCTION firewall.ban_effect(p_kind text, p_subject text, p_surface text)
RETURNS text
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    canon text := firewall.canonical_subject(p_kind, p_subject);
BEGIN
    IF canon IS NULL THEN
        RETURN NULL;
    END IF;
    IF p_kind = 'ip' THEN
        RETURN (
            SELECT b.effect FROM firewall.bans b
             WHERE b.addr >>= canon::inet
               AND b.addr IS NOT NULL
               AND b.revoked_at IS NULL
               AND (b.expires_at IS NULL OR b.expires_at > now())
             ORDER BY CASE b.effect WHEN 'ban' THEN 1 WHEN 'mute' THEN 2 ELSE 3 END
             LIMIT 1
        );
    END IF;
    RETURN (
        SELECT b.effect FROM firewall.bans b
         WHERE b.subject_kind = p_kind
           AND b.subject = canon
           AND b.surface IN ('global', p_surface)
           AND b.revoked_at IS NULL
           AND (b.expires_at IS NULL OR b.expires_at > now())
         ORDER BY CASE b.effect WHEN 'ban' THEN 1 WHEN 'mute' THEN 2 ELSE 3 END
         LIMIT 1
    );
END;
$$;

CREATE OR REPLACE FUNCTION firewall.is_banned(p_kind text, p_subject text, p_surface text)
RETURNS boolean
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT coalesce(firewall.ban_effect(p_kind, p_subject, p_surface) = 'ban', false);
$$;

-- MODERATOR or CONTENT_MODERATE (or superadmin) for a staff actor; a
-- `system:` actor is a service, already trusted by holding service_role.
CREATE OR REPLACE FUNCTION firewall.assert_moderator(p_actor text)
RETURNS void
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF NOT firewall.valid_actor(p_actor) THEN
        RAISE EXCEPTION 'invalid actor' USING ERRCODE = 'invalid_parameter_value';
    END IF;
    IF p_actor LIKE 'system:%' THEN
        RETURN;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM staff.members
         WHERE user_id = p_actor::uuid
           AND (permissions & x'40001002'::int) <> 0
    ) THEN
        RAISE EXCEPTION 'staff permissions required' USING ERRCODE = 'insufficient_privilege';
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION firewall.service_ban(
    p_actor         text,
    p_kind          text,
    p_subject       text,
    p_surface       text,
    p_effect        text,
    p_reason        text,
    p_public_reason text DEFAULT NULL,
    p_duration_secs integer DEFAULT NULL
)
RETURNS firewall.bans
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    canon text := firewall.canonical_subject(p_kind, p_subject);
    b firewall.bans;
BEGIN
    PERFORM firewall.assert_moderator(p_actor);
    IF canon IS NULL THEN
        RAISE EXCEPTION 'invalid % subject', p_kind USING ERRCODE = 'invalid_parameter_value';
    END IF;
    IF p_duration_secs IS NOT NULL AND p_duration_secs <= 0 THEN
        RAISE EXCEPTION 'duration must be positive' USING ERRCODE = 'invalid_parameter_value';
    END IF;
    INSERT INTO firewall.bans (subject_kind, subject, surface, effect, reason, public_reason,
                               created_by, expires_at)
    VALUES (p_kind, canon, p_surface, p_effect, p_reason, p_public_reason, p_actor,
            now() + make_interval(secs => p_duration_secs))
    RETURNING * INTO b;
    INSERT INTO firewall.actions (kind, actor, target, reason)
    VALUES ('ban', p_actor, b.id::text, p_reason);
    RETURN b;
END;
$$;

CREATE OR REPLACE FUNCTION firewall.service_unban(p_actor text, p_ban_id uuid, p_reason text)
RETURNS firewall.bans
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    b firewall.bans;
BEGIN
    PERFORM firewall.assert_moderator(p_actor);
    IF length(btrim(coalesce(p_reason, ''))) = 0 THEN
        RAISE EXCEPTION 'reason required' USING ERRCODE = 'invalid_parameter_value';
    END IF;
    UPDATE firewall.bans SET revoked_at = now(), revoked_by = p_actor
     WHERE id = p_ban_id AND revoked_at IS NULL
    RETURNING * INTO b;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'no ban % in force', p_ban_id USING ERRCODE = 'no_data_found';
    END IF;
    INSERT INTO firewall.actions (kind, actor, target, reason)
    VALUES ('unban', p_actor, b.id::text, p_reason);
    RETURN b;
END;
$$;

REVOKE ALL ON FUNCTION firewall.ban_effect(text, text, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.is_banned(text, text, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.assert_moderator(text) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION firewall.service_ban(text, text, text, text, text, text, text, integer) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.service_unban(text, uuid, text) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION firewall.ban_effect(text, text, text) TO service_role;
GRANT EXECUTE ON FUNCTION firewall.is_banned(text, text, text) TO service_role;
GRANT EXECUTE ON FUNCTION firewall.service_ban(text, text, text, text, text, text, text, integer) TO service_role;
GRANT EXECUTE ON FUNCTION firewall.service_unban(text, uuid, text) TO service_role;

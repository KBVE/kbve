-- migrate:up

-- ============================================================
-- FIREWALL — bans, word rules and limit overrides for every surface,
-- in the shape of kbve.platform.v1 firewall.proto (docs/plans/firewall).
-- Values are the proto enum names without their prefix, lowercased.
-- Writes go through the service_* definers, which keep the audit log;
-- service_role reads the tables and nothing else writes them.
--
-- Source of truth: schemas/proto/kbve/platform/v1/firewall.proto
-- Depends on: 20260307210000 (staff.members)
-- ============================================================

CREATE SCHEMA IF NOT EXISTS firewall;
REVOKE ALL ON SCHEMA firewall FROM PUBLIC, anon, authenticated;
GRANT USAGE ON SCHEMA firewall TO service_role;

CREATE DOMAIN firewall.subject_kind AS text
    CHECK (VALUE IN ('user', 'ip', 'steam', 'discord', 'minecraft', 'api_key', 'nick'));
CREATE DOMAIN firewall.surface AS text
    CHECK (VALUE IN ('global', 'chat', 'forum', 'bbs', 'mail', 'rareicon', 'minecraft',
                     'discordsh', 'profile', 'api', 'wallet'));
CREATE DOMAIN firewall.ban_effect AS text
    CHECK (VALUE IN ('ban', 'mute', 'hide'));
CREATE DOMAIN firewall.match_kind AS text
    CHECK (VALUE IN ('word', 'substring', 'regex'));
CREATE DOMAIN firewall.word_category AS text
    CHECK (VALUE IN ('profanity', 'slur', 'link', 'spam', 'reserved'));
CREATE DOMAIN firewall.word_action AS text
    CHECK (VALUE IN ('block', 'mask', 'flag'));
CREATE DOMAIN firewall.limit_kind AS text
    CHECK (VALUE IN ('window', 'concurrent'));
CREATE DOMAIN firewall.limit_action AS text
    CHECK (VALUE IN ('throttle', 'refuse', 'kick'));
CREATE DOMAIN firewall.action_kind AS text
    CHECK (VALUE IN ('ban', 'unban', 'word_add', 'word_change', 'word_remove',
                     'limit_set', 'limit_clear'));

-- The one spelling of a subject (FirewallSubjectKind), or NULL when the value
-- is not one.
CREATE FUNCTION firewall.canonical_subject(p_kind text, p_value text)
RETURNS text
LANGUAGE plpgsql
IMMUTABLE
SET search_path = ''
AS $$
DECLARE
    v inet;
BEGIN
    CASE p_kind
    WHEN 'user', 'minecraft' THEN
        RETURN p_value::uuid::text;
    WHEN 'ip' THEN
        v := p_value::inet;
        IF family(v) = 6 AND v <<= '::ffff:0.0.0.0/96'::inet THEN
            v := set_masklen('0.0.0.0'::inet + (host(v)::inet - '::ffff:0.0.0.0'::inet),
                             masklen(v) - 96);
        END IF;
        IF masklen(v) = (CASE family(v) WHEN 4 THEN 32 ELSE 128 END) THEN
            RETURN host(v);
        END IF;
        RETURN network(v)::text;
    WHEN 'steam', 'discord' THEN
        RETURN CASE WHEN p_value ~ '^[1-9][0-9]{0,19}$'
                         AND (length(p_value) < 20 OR p_value COLLATE "C" <= '18446744073709551615')
                    THEN p_value END;
    WHEN 'nick' THEN
        RETURN CASE WHEN p_value ~ '^[^[:space:],*?!@]{1,64}$' THEN lower(p_value) END;
    WHEN 'api_key' THEN
        RETURN CASE WHEN p_value ~ '^[A-Za-z0-9_-]{1,64}$' THEN p_value END;
    ELSE
        RETURN NULL;
    END CASE;
EXCEPTION WHEN invalid_text_representation THEN
    RETURN NULL;
END;
$$;

-- A staff auth user id, or `system:<service>`.
CREATE FUNCTION firewall.valid_actor(p_actor text)
RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT coalesce(
        p_actor ~ '^system:[a-z0-9][a-z0-9-]{0,62}$'
        OR p_actor ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
        false);
$$;

CREATE TABLE firewall.bans (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    subject_kind  firewall.subject_kind NOT NULL,
    subject       text NOT NULL,
    surface       firewall.surface NOT NULL,
    effect        firewall.ban_effect NOT NULL,
    reason        text NOT NULL CHECK (length(btrim(reason)) BETWEEN 1 AND 2000),
    public_reason text CHECK (length(btrim(public_reason)) BETWEEN 1 AND 500),
    created_by    text NOT NULL CHECK (firewall.valid_actor(created_by)),
    created_at    timestamptz NOT NULL DEFAULT now(),
    expires_at    timestamptz CHECK (expires_at > created_at),
    revoked_at    timestamptz,
    revoked_by    text CHECK (revoked_by IS NULL OR firewall.valid_actor(revoked_by)),
    CONSTRAINT bans_subject_canonical
        CHECK (subject IS NOT DISTINCT FROM firewall.canonical_subject(subject_kind, subject)),
    CONSTRAINT bans_revoked_whole CHECK ((revoked_at IS NULL) = (revoked_by IS NULL)),
    -- One list of address bans, so an appeal has one place to look.
    CONSTRAINT bans_ip_global CHECK (subject_kind <> 'ip' OR surface = 'global'),
    addr          inet GENERATED ALWAYS AS
                      (CASE WHEN subject_kind = 'ip' THEN subject::inet END) STORED,
    -- No range wide enough to take in a whole provider, or everyone.
    CONSTRAINT bans_ip_narrow
        CHECK (masklen(addr) >= CASE family(addr) WHEN 4 THEN 16 ELSE 48 END)
);
CREATE INDEX bans_in_force ON firewall.bans (subject_kind, subject) WHERE revoked_at IS NULL;
CREATE INDEX bans_addr_in_force ON firewall.bans USING gist (addr inet_ops)
    WHERE addr IS NOT NULL AND revoked_at IS NULL;

CREATE TABLE firewall.words (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    pattern     text NOT NULL CHECK (length(pattern) BETWEEN 1 AND 500),
    match_kind  firewall.match_kind NOT NULL,
    category    firewall.word_category NOT NULL,
    action      firewall.word_action NOT NULL,
    -- Empty means every surface.
    surfaces    firewall.surface[] NOT NULL DEFAULT '{}'
                    CHECK (NOT 'global' = ANY (surfaces::text[])
                           AND array_position(surfaces, NULL) IS NULL),
    exceptions  text[] NOT NULL DEFAULT '{}' CHECK (array_position(exceptions, NULL) IS NULL),
    active      boolean NOT NULL DEFAULT true,
    created_by  text NOT NULL CHECK (firewall.valid_actor(created_by)),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT words_pattern_once UNIQUE (match_kind, pattern)
);

CREATE TABLE firewall.limits (
    surface            firewall.surface NOT NULL,
    name               text NOT NULL CHECK (name ~ '^[a-z][a-z0-9_]{0,31}$'),
    key_kind           firewall.subject_kind NOT NULL,
    kind               firewall.limit_kind NOT NULL,
    window_secs        integer NOT NULL CHECK (window_secs >= 0),
    count_refused_only boolean NOT NULL DEFAULT false,
    updated_by         text NOT NULL CHECK (firewall.valid_actor(updated_by)),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (surface, name, key_kind),
    CONSTRAINT limits_window_matches_kind CHECK ((kind = 'concurrent') = (window_secs = 0)),
    CONSTRAINT limits_repeat_is_a_window CHECK (name <> 'repeat' OR kind = 'window')
);

CREATE TABLE firewall.limit_steps (
    surface  firewall.surface NOT NULL,
    name     text NOT NULL,
    key_kind firewall.subject_kind NOT NULL,
    max      integer NOT NULL CHECK (max > 0),
    action   firewall.limit_action NOT NULL,
    PRIMARY KEY (surface, name, key_kind, max),
    FOREIGN KEY (surface, name, key_kind)
        REFERENCES firewall.limits (surface, name, key_kind) ON DELETE CASCADE
);

CREATE TABLE firewall.actions (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    kind       firewall.action_kind NOT NULL,
    actor      text NOT NULL CHECK (firewall.valid_actor(actor)),
    -- Ban or word id, or `<surface>/<name>/<key>` for a limit with full enum
    -- value names (`FIREWALL_SURFACE_CHAT/send/FIREWALL_SUBJECT_KIND_USER`).
    target     text NOT NULL,
    reason     text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX actions_target ON firewall.actions (target, created_at DESC);

CREATE FUNCTION firewall.actions_append_only()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    RAISE EXCEPTION 'firewall.actions is append-only' USING ERRCODE = 'insufficient_privilege';
END;
$$;
CREATE TRIGGER actions_no_update BEFORE UPDATE OR DELETE ON firewall.actions
    FOR EACH ROW EXECUTE FUNCTION firewall.actions_append_only();
CREATE TRIGGER actions_no_truncate BEFORE TRUNCATE ON firewall.actions
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.actions_append_only();

-- FirewallSnapshot.version: one step per transaction that changes a rule,
-- announced to the publisher on `firewall_changed`.
CREATE TABLE firewall.state (
    one        boolean PRIMARY KEY DEFAULT true CHECK (one),
    version    bigint NOT NULL DEFAULT 0,
    changed_at timestamptz NOT NULL DEFAULT now(),
    -- The transaction that last stepped it; out of any caller's reach.
    changed_in xid8
);
INSERT INTO firewall.state DEFAULT VALUES;

CREATE FUNCTION firewall.bump_version()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v bigint;
BEGIN
    UPDATE firewall.state
       SET version = version + 1, changed_at = now(), changed_in = pg_current_xact_id()
     WHERE changed_in IS DISTINCT FROM pg_current_xact_id()
    RETURNING version INTO v;
    IF FOUND THEN
        PERFORM pg_notify('firewall_changed', v::text);
    END IF;
    RETURN NULL;
END;
$$;
CREATE TRIGGER bans_bump AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON firewall.bans
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.bump_version();
CREATE TRIGGER words_bump AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON firewall.words
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.bump_version();
CREATE TRIGGER limits_bump AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON firewall.limits
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.bump_version();
CREATE TRIGGER limit_steps_bump AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON firewall.limit_steps
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.bump_version();

-- The strongest ban in force on a subject for a surface, global ones included;
-- an address matches a ban on any range holding it.
CREATE FUNCTION firewall.ban_effect(p_kind text, p_subject text, p_surface text)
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

CREATE FUNCTION firewall.is_banned(p_kind text, p_subject text, p_surface text)
RETURNS boolean
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT coalesce(firewall.ban_effect(p_kind, p_subject, p_surface) = 'ban', false);
$$;

-- MODERATOR or CONTENT_MODERATE (or superadmin) for a staff actor; a
-- `system:` actor is a service, already trusted by holding service_role.
CREATE FUNCTION firewall.assert_moderator(p_actor text)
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

CREATE FUNCTION firewall.service_ban(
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

CREATE FUNCTION firewall.service_unban(p_actor text, p_ban_id uuid, p_reason text)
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

DO $$
DECLARE
    t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['bans', 'words', 'limits', 'limit_steps', 'actions', 'state'] LOOP
        EXECUTE format('ALTER TABLE firewall.%I ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('CREATE POLICY service_role_read ON firewall.%I FOR SELECT TO service_role USING (true)', t);
        EXECUTE format('REVOKE ALL ON firewall.%I FROM PUBLIC, anon, authenticated, service_role', t);
        EXECUTE format('GRANT SELECT ON firewall.%I TO service_role', t);
    END LOOP;
END $$;

REVOKE ALL ON FUNCTION firewall.canonical_subject(text, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.valid_actor(text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.ban_effect(text, text, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.is_banned(text, text, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.assert_moderator(text) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION firewall.service_ban(text, text, text, text, text, text, text, integer) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.service_unban(text, uuid, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.bump_version() FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION firewall.actions_append_only() FROM PUBLIC, anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION firewall.canonical_subject(text, text) TO service_role;
GRANT EXECUTE ON FUNCTION firewall.valid_actor(text) TO service_role;
GRANT EXECUTE ON FUNCTION firewall.ban_effect(text, text, text) TO service_role;
GRANT EXECUTE ON FUNCTION firewall.is_banned(text, text, text) TO service_role;
GRANT EXECUTE ON FUNCTION firewall.service_ban(text, text, text, text, text, text, text, integer) TO service_role;
GRANT EXECUTE ON FUNCTION firewall.service_unban(text, uuid, text) TO service_role;

-- The gateway's link markers, and the profanity and slur rows of the username
-- banlist, for the surfaces that read them today. The banlist rows stay where
-- they are until usernames read this table.
WITH seeded AS (
    INSERT INTO firewall.words (pattern, match_kind, category, action, surfaces, created_by)
    VALUES ('://|www\.|discord\.gg|\.gg/|t\.me/|bit\.ly|tinyurl', 'regex', 'link', 'block',
            '{chat}', 'system:dbmate')
    RETURNING id
)
INSERT INTO firewall.actions (kind, actor, target, reason)
SELECT 'word_add', 'system:dbmate', id::text, 'the chat gateway link markers' FROM seeded;

DO $$
BEGIN
    IF to_regclass('profile.username_banlist') IS NOT NULL THEN
        WITH seeded AS (
            INSERT INTO firewall.words (pattern, match_kind, category, action, surfaces, created_by)
            SELECT CASE WHEN b.pattern ~ '^[A-Za-z0-9]+$' THEN lower(b.pattern) ELSE b.pattern END,
                   CASE WHEN b.pattern ~ '^[A-Za-z0-9]+$' THEN 'substring' ELSE 'regex' END,
                   b.category, 'block', '{chat,profile}', 'system:dbmate'
              FROM profile.username_banlist b
             WHERE b.is_active AND b.category IN ('profanity', 'slur')
            ON CONFLICT ON CONSTRAINT words_pattern_once DO NOTHING
            RETURNING id
        )
        INSERT INTO firewall.actions (kind, actor, target, reason)
        SELECT 'word_add', 'system:dbmate', id::text, 'seeded from profile.username_banlist'
          FROM seeded;
        -- Text is matched lowercased; an uppercase literal here never matches.
        IF EXISTS (SELECT 1 FROM firewall.words
                    WHERE match_kind = 'regex' AND pattern ~ '(^|[^\\])[A-Z]') THEN
            RAISE NOTICE 'firewall.words holds regex rows with uppercase letters to rewrite';
        END IF;
    END IF;
END $$;

DO $$
BEGIN
    IF has_function_privilege('anon', 'firewall.service_ban(text, text, text, text, text, text, text, integer)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'firewall.ban_effect(text, text, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'firewall functions reachable by anon or authenticated';
    END IF;
    IF has_table_privilege('service_role', 'firewall.bans', 'INSERT')
       OR has_table_privilege('service_role', 'firewall.actions', 'UPDATE') THEN
        RAISE EXCEPTION 'service_role can write firewall tables directly';
    END IF;
    IF NOT has_function_privilege('service_role', 'firewall.service_ban(text, text, text, text, text, text, text, integer)', 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'firewall.service_unban(text, uuid, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'service_role cannot ban';
    END IF;
END $$;

-- migrate:down

DROP SCHEMA IF EXISTS firewall CASCADE;

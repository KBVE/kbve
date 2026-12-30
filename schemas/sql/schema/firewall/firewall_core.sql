-- Mirror of dbmate/migrations/20261128194543_firewall_schema_init.sql and
-- 20261205211701_firewall_publisher_reader.sql (up), without the word rules the
-- first seeds. The shape comes from schemas/proto/kbve/platform/v1/firewall.proto.

CREATE SCHEMA IF NOT EXISTS firewall;
REVOKE ALL ON SCHEMA firewall FROM PUBLIC, anon, authenticated;
GRANT USAGE ON SCHEMA firewall TO service_role;

DO $$ BEGIN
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
EXCEPTION WHEN duplicate_object THEN NULL;
END $$;

-- The one spelling of a subject (FirewallSubjectKind), or NULL when the value
-- is not one.
CREATE OR REPLACE FUNCTION firewall.canonical_subject(p_kind text, p_value text)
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
CREATE OR REPLACE FUNCTION firewall.valid_actor(p_actor text)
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

CREATE TABLE IF NOT EXISTS firewall.bans (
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
CREATE INDEX IF NOT EXISTS bans_in_force ON firewall.bans (subject_kind, subject) WHERE revoked_at IS NULL;
CREATE INDEX IF NOT EXISTS bans_addr_in_force ON firewall.bans USING gist (addr inet_ops)
    WHERE addr IS NOT NULL AND revoked_at IS NULL;

CREATE TABLE IF NOT EXISTS firewall.words (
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

CREATE TABLE IF NOT EXISTS firewall.limits (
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

CREATE TABLE IF NOT EXISTS firewall.limit_steps (
    surface  firewall.surface NOT NULL,
    name     text NOT NULL,
    key_kind firewall.subject_kind NOT NULL,
    max      integer NOT NULL CHECK (max > 0),
    action   firewall.limit_action NOT NULL,
    PRIMARY KEY (surface, name, key_kind, max),
    FOREIGN KEY (surface, name, key_kind)
        REFERENCES firewall.limits (surface, name, key_kind) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS firewall.actions (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    kind       firewall.action_kind NOT NULL,
    actor      text NOT NULL CHECK (firewall.valid_actor(actor)),
    -- Ban or word id, or `<surface>/<name>/<key>` for a limit with full enum
    -- value names (`FIREWALL_SURFACE_CHAT/send/FIREWALL_SUBJECT_KIND_USER`).
    target     text NOT NULL,
    reason     text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS actions_target ON firewall.actions (target, created_at DESC);

CREATE OR REPLACE FUNCTION firewall.actions_append_only()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    RAISE EXCEPTION 'firewall.actions is append-only' USING ERRCODE = 'insufficient_privilege';
END;
$$;
CREATE OR REPLACE TRIGGER actions_no_update BEFORE UPDATE OR DELETE ON firewall.actions
    FOR EACH ROW EXECUTE FUNCTION firewall.actions_append_only();
CREATE OR REPLACE TRIGGER actions_no_truncate BEFORE TRUNCATE ON firewall.actions
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.actions_append_only();

-- FirewallSnapshot.version: one step per transaction that changes a rule,
-- announced to the publisher on `firewall_changed`.
CREATE TABLE IF NOT EXISTS firewall.state (
    one        boolean PRIMARY KEY DEFAULT true CHECK (one),
    version    bigint NOT NULL DEFAULT 0,
    changed_at timestamptz NOT NULL DEFAULT now(),
    -- The transaction that last stepped it; out of any caller's reach.
    changed_in xid8
);
INSERT INTO firewall.state DEFAULT VALUES ON CONFLICT DO NOTHING;

CREATE OR REPLACE FUNCTION firewall.bump_version()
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
CREATE OR REPLACE TRIGGER bans_bump AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON firewall.bans
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.bump_version();
CREATE OR REPLACE TRIGGER words_bump AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON firewall.words
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.bump_version();
CREATE OR REPLACE TRIGGER limits_bump AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON firewall.limits
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.bump_version();
CREATE OR REPLACE TRIGGER limit_steps_bump AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON firewall.limit_steps
    FOR EACH STATEMENT EXECUTE FUNCTION firewall.bump_version();

ALTER TABLE firewall.bans ENABLE ROW LEVEL SECURITY;
ALTER TABLE firewall.words ENABLE ROW LEVEL SECURITY;
ALTER TABLE firewall.limits ENABLE ROW LEVEL SECURITY;
ALTER TABLE firewall.limit_steps ENABLE ROW LEVEL SECURITY;
ALTER TABLE firewall.actions ENABLE ROW LEVEL SECURITY;
ALTER TABLE firewall.state ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS service_role_read ON firewall.bans;
CREATE POLICY service_role_read ON firewall.bans FOR SELECT TO service_role USING (true);
DROP POLICY IF EXISTS service_role_read ON firewall.words;
CREATE POLICY service_role_read ON firewall.words FOR SELECT TO service_role USING (true);
DROP POLICY IF EXISTS service_role_read ON firewall.limits;
CREATE POLICY service_role_read ON firewall.limits FOR SELECT TO service_role USING (true);
DROP POLICY IF EXISTS service_role_read ON firewall.limit_steps;
CREATE POLICY service_role_read ON firewall.limit_steps FOR SELECT TO service_role USING (true);
DROP POLICY IF EXISTS service_role_read ON firewall.actions;
CREATE POLICY service_role_read ON firewall.actions FOR SELECT TO service_role USING (true);
DROP POLICY IF EXISTS service_role_read ON firewall.state;
CREATE POLICY service_role_read ON firewall.state FOR SELECT TO service_role USING (true);

REVOKE ALL ON firewall.bans FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON firewall.words FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON firewall.limits FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON firewall.limit_steps FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON firewall.actions FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON firewall.state FROM PUBLIC, anon, authenticated, service_role;
GRANT SELECT ON firewall.bans TO service_role;
GRANT SELECT ON firewall.words TO service_role;
GRANT SELECT ON firewall.limits TO service_role;
GRANT SELECT ON firewall.limit_steps TO service_role;
GRANT SELECT ON firewall.actions TO service_role;
GRANT SELECT ON firewall.state TO service_role;

REVOKE ALL ON FUNCTION firewall.canonical_subject(text, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.valid_actor(text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION firewall.bump_version() FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION firewall.actions_append_only() FROM PUBLIC, anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION firewall.canonical_subject(text, text) TO service_role;
GRANT EXECUTE ON FUNCTION firewall.valid_actor(text) TO service_role;

-- services/firewall's own login, made in ../roles/roles.sql: the rules and the
-- version, never the audit log, nor why a ban was made or by whom.
GRANT USAGE ON SCHEMA firewall TO firewall_publisher;

DROP POLICY IF EXISTS firewall_publisher_read ON firewall.bans;
CREATE POLICY firewall_publisher_read ON firewall.bans FOR SELECT TO firewall_publisher USING (true);
DROP POLICY IF EXISTS firewall_publisher_read ON firewall.words;
CREATE POLICY firewall_publisher_read ON firewall.words FOR SELECT TO firewall_publisher USING (true);
DROP POLICY IF EXISTS firewall_publisher_read ON firewall.limits;
CREATE POLICY firewall_publisher_read ON firewall.limits FOR SELECT TO firewall_publisher USING (true);
DROP POLICY IF EXISTS firewall_publisher_read ON firewall.limit_steps;
CREATE POLICY firewall_publisher_read ON firewall.limit_steps FOR SELECT TO firewall_publisher USING (true);
DROP POLICY IF EXISTS firewall_publisher_read ON firewall.state;
CREATE POLICY firewall_publisher_read ON firewall.state FOR SELECT TO firewall_publisher USING (true);

GRANT SELECT ON firewall.words TO firewall_publisher;
GRANT SELECT ON firewall.limits TO firewall_publisher;
GRANT SELECT ON firewall.limit_steps TO firewall_publisher;
GRANT SELECT ON firewall.state TO firewall_publisher;
GRANT SELECT (id, subject_kind, subject, surface, effect, public_reason, expires_at, revoked_at)
    ON firewall.bans TO firewall_publisher;

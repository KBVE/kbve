-- ============================================================
-- DISCORDSH SERVERS — Discord server and bot directory listings
--
-- Creates the discordsh schema, shared validation/trigger
-- functions, and the listings table with its two kind tables,
-- servers and bots, under full RLS lockdown.
--
-- Security:
--   - anon/authenticated have no access; every read goes through a service function
--   - No direct INSERT or UPDATE for authenticated — writes go through service functions behind kbve-ballot
--   - status, counters, bumped_at, verified_at, is_online, owner_id frozen from client writes
--   - service_role has full access via RLS bypass + trigger bypass
--   - All SECURITY DEFINER functions: search_path='', REVOKE from PUBLIC
--   - Rate limit: max 5 pending submissions per user
--
-- Prerequisite: gen_ulid() must exist
-- ============================================================

BEGIN;

-- Ensure gen_ulid() is available
DO $$
BEGIN
    PERFORM 'gen_ulid()'::regprocedure;
EXCEPTION WHEN undefined_function THEN
    RAISE EXCEPTION 'gen_ulid() function not found. Run the ULID generator setup first.';
END $$;

-- ===========================================
-- SCHEMA + PERMISSIONS
-- ===========================================

CREATE SCHEMA IF NOT EXISTS discordsh;
ALTER SCHEMA discordsh OWNER TO postgres;

GRANT USAGE ON SCHEMA discordsh TO service_role;
GRANT ALL ON ALL TABLES IN SCHEMA discordsh TO service_role;
GRANT ALL ON ALL SEQUENCES IN SCHEMA discordsh TO service_role;
GRANT ALL ON ALL FUNCTIONS IN SCHEMA discordsh TO service_role;
GRANT ALL ON ALL ROUTINES IN SCHEMA discordsh TO service_role;

ALTER DEFAULT PRIVILEGES IN SCHEMA discordsh GRANT ALL ON TABLES TO service_role;
ALTER DEFAULT PRIVILEGES IN SCHEMA discordsh GRANT ALL ON SEQUENCES TO service_role;
ALTER DEFAULT PRIVILEGES IN SCHEMA discordsh GRANT ALL ON FUNCTIONS TO service_role;
ALTER DEFAULT PRIVILEGES IN SCHEMA discordsh GRANT ALL ON ROUTINES TO service_role;

ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA discordsh GRANT ALL ON TABLES TO service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA discordsh GRANT ALL ON SEQUENCES TO service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA discordsh GRANT ALL ON FUNCTIONS TO service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA discordsh GRANT ALL ON ROUTINES TO service_role;

-- Global revoke on schema objects from non-service roles (mc pattern)
REVOKE ALL ON ALL TABLES IN SCHEMA discordsh FROM PUBLIC, anon, authenticated;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA discordsh FROM PUBLIC, anon, authenticated;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA discordsh FROM PUBLIC, anon, authenticated;

ALTER DEFAULT PRIVILEGES IN SCHEMA discordsh
    REVOKE ALL ON TABLES FROM PUBLIC, anon, authenticated;
ALTER DEFAULT PRIVILEGES IN SCHEMA discordsh
    REVOKE ALL ON SEQUENCES FROM PUBLIC, anon, authenticated;
ALTER DEFAULT PRIVILEGES IN SCHEMA discordsh
    REVOKE ALL ON FUNCTIONS FROM PUBLIC, anon, authenticated;

-- ===========================================
-- VALIDATION FUNCTIONS
-- ===========================================

-- Rejects whitespace-only text, C0/C1 control chars, zero-width chars, bidi marks and overrides.
-- Allows tab (\x09), newline (\x0A), carriage return (\x0D) for multi-line fields.
CREATE OR REPLACE FUNCTION discordsh.is_safe_text(txt TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql IMMUTABLE
SET search_path = ''
AS $$
BEGIN
    IF txt IS NULL THEN RETURN true; END IF;
    IF btrim(txt) = '' THEN RETURN false; END IF;
    IF txt ~ E'[\\x00-\\x08\\x0B\\x0C\\x0E-\\x1F\\x7F-\\x9F]' THEN RETURN false; END IF;
    IF txt ~ E'[\\u200B\\u200C\\u200D\\u200E\\u200F\\u202A\\u202B\\u202C\\u202D\\u202E\\uFEFF\\u2060\\u2066\\u2067\\u2068\\u2069\\u061C]' THEN RETURN false; END IF;
    RETURN true;
END;
$$;

COMMENT ON FUNCTION discordsh.is_safe_text IS
    'Belt-and-suspenders text validation: blocks whitespace-only, control chars, zero-width/bidi abuse';

REVOKE ALL ON FUNCTION discordsh.is_safe_text(TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.is_safe_text(TEXT) TO service_role;

-- Validates URLs: must start with http:// or https://, no whitespace or control chars, max 2048 chars.
CREATE OR REPLACE FUNCTION discordsh.is_safe_url(url TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql IMMUTABLE
SET search_path = ''
AS $$
BEGIN
    IF url IS NULL THEN RETURN true; END IF;
    IF char_length(url) > 2048 THEN RETURN false; END IF;
    IF url !~ '^https?://.+' THEN RETURN false; END IF;
    IF url ~ E'[\\x00-\\x20\\x7F]' THEN RETURN false; END IF;
    RETURN true;
END;
$$;

COMMENT ON FUNCTION discordsh.is_safe_url IS
    'URL validation: http or https, no whitespace/control chars, max 2048 chars';

REVOKE ALL ON FUNCTION discordsh.is_safe_url(TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.is_safe_url(TEXT) TO service_role;

-- Validates tags array: max 10 tags, each 1-50 chars, lowercase slug-safe.
CREATE OR REPLACE FUNCTION discordsh.are_valid_tags(tags TEXT[])
RETURNS BOOLEAN
LANGUAGE plpgsql IMMUTABLE
SET search_path = ''
AS $$
DECLARE
    t TEXT;
BEGIN
    IF tags IS NULL OR array_length(tags, 1) IS NULL THEN RETURN true; END IF;
    IF array_length(tags, 1) > 10 THEN RETURN false; END IF;
    FOREACH t IN ARRAY tags LOOP
        IF t IS NULL OR btrim(t) = '' OR char_length(t) > 50 THEN RETURN false; END IF;
        IF t !~ '^[a-z0-9][a-z0-9_-]*$' THEN RETURN false; END IF;
    END LOOP;
    RETURN true;
END;
$$;

COMMENT ON FUNCTION discordsh.are_valid_tags IS
    'Tag array validation: max 10 tags, slug-safe lowercase, 1-50 chars each';

REVOKE ALL ON FUNCTION discordsh.are_valid_tags(TEXT[]) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.are_valid_tags(TEXT[]) TO service_role;

-- Validates categories array: max 3 categories, values 1-12 (ServerCategory proto enum).
-- Empty arrays are allowed (uncategorized). Rejects duplicates.
CREATE OR REPLACE FUNCTION discordsh.are_valid_categories(cats SMALLINT[])
RETURNS BOOLEAN
LANGUAGE plpgsql IMMUTABLE
SET search_path = ''
AS $$
DECLARE
    c SMALLINT;
BEGIN
    -- NULL or empty array = valid (uncategorized)
    IF cats IS NULL OR array_length(cats, 1) IS NULL THEN
        RETURN true;
    END IF;
    IF array_length(cats, 1) > 3 THEN RETURN false; END IF;

    -- Reject duplicates: distinct count must equal array length
    IF (SELECT count(DISTINCT v) FROM unnest(cats) AS v) <> array_length(cats, 1) THEN
        RETURN false;
    END IF;

    FOREACH c IN ARRAY cats LOOP
        IF c < 1 OR c > 12 THEN RETURN false; END IF;
    END LOOP;
    RETURN true;
END;
$$;

COMMENT ON FUNCTION discordsh.are_valid_categories IS
    'Category array validation: max 3 unique categories, values 1-12 (ServerCategory proto enum). Empty allowed.';

REVOKE ALL ON FUNCTION discordsh.are_valid_categories(SMALLINT[]) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.are_valid_categories(SMALLINT[]) TO service_role;

-- ===========================================
-- TRIGGER FUNCTIONS
-- ===========================================

-- Auto-update updated_at on row modification
CREATE OR REPLACE FUNCTION discordsh.trg_servers_updated_at()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    NEW.updated_at = NOW();
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.trg_servers_updated_at() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.trg_servers_updated_at() TO service_role;
ALTER FUNCTION discordsh.trg_servers_updated_at() OWNER TO service_role;

-- Prevents client-supplied created_at; forces server-side NOW().
-- On INSERT: sets created_at = NOW(), clears updated_at.
-- On UPDATE: freezes created_at to original value.
CREATE OR REPLACE FUNCTION discordsh.protect_timestamps()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        NEW.created_at := NOW();
        NEW.updated_at := NULL;
    ELSIF TG_OP = 'UPDATE' THEN
        NEW.created_at := OLD.created_at;
    END IF;
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.protect_timestamps() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.protect_timestamps() TO service_role;
ALTER FUNCTION discordsh.protect_timestamps() OWNER TO service_role;

-- Protects server-managed columns from client-side mutation. A client
-- writing directly is current_user anon or authenticated; a service
-- function, owned by service_role, is not. auth.role() cannot tell them
-- apart: a signed-in user's JWT role reaches a trigger fired inside a
-- service function, and froze vote_count for every vote a user cast.
CREATE OR REPLACE FUNCTION discordsh.protect_listings_columns()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF current_user NOT IN ('anon', 'authenticated') THEN RETURN NEW; END IF;

    NEW.listing_id     := OLD.listing_id;
    NEW.kind           := OLD.kind;
    NEW.owner_id       := OLD.owner_id;
    NEW.vote_count     := OLD.vote_count;
    NEW.status         := OLD.status;
    NEW.verified_at    := OLD.verified_at;
    NEW.bumped_at      := OLD.bumped_at;
    NEW.featured_until := OLD.featured_until;

    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.protect_listings_columns() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.protect_listings_columns() TO service_role;
ALTER FUNCTION discordsh.protect_listings_columns() OWNER TO service_role;

CREATE OR REPLACE FUNCTION discordsh.protect_servers_columns()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF current_user NOT IN ('anon', 'authenticated') THEN RETURN NEW; END IF;

    NEW.server_id       := OLD.server_id;
    NEW.member_count    := OLD.member_count;
    NEW.is_online       := OLD.is_online;
    NEW.presence_count  := OLD.presence_count;
    NEW.refreshed_at    := OLD.refreshed_at;
    NEW.invite_failures := OLD.invite_failures;

    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.protect_servers_columns() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.protect_servers_columns() TO service_role;
ALTER FUNCTION discordsh.protect_servers_columns() OWNER TO service_role;

CREATE OR REPLACE FUNCTION discordsh.protect_bots_columns()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF current_user NOT IN ('anon', 'authenticated') THEN RETURN NEW; END IF;

    NEW.bot_id       := OLD.bot_id;
    NEW.server_count := OLD.server_count;
    NEW.shard_count  := OLD.shard_count;
    NEW.stats_at     := OLD.stats_at;

    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.protect_bots_columns() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.protect_bots_columns() TO service_role;
ALTER FUNCTION discordsh.protect_bots_columns() OWNER TO service_role;

-- ===========================================
-- TABLE: discordsh.listings
--
-- What every listing shares. A server or a bot is one row here plus one
-- row in servers or bots, keyed by the same snowflake; kind rides in the
-- child's foreign key so a child can only hang off a listing of its kind.
-- ===========================================

CREATE TABLE IF NOT EXISTS discordsh.listings (
    listing_id      TEXT PRIMARY KEY
                    CHECK (listing_id ~ '^\d{17,20}$'),
    kind            TEXT NOT NULL
                    CONSTRAINT listings_kind_valid CHECK (kind IN ('server', 'bot')),
    owner_id        UUID NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,

    -- The listing's own path segment. Unique across kinds and statuses,
    -- so a banned listing's slug cannot be taken to pose as it.
    slug            TEXT UNIQUE
                    CONSTRAINT listings_slug_valid
                    CHECK (slug ~ '^[a-z0-9](?:[a-z0-9-]{0,30}[a-z0-9])?$'),

    name            TEXT NOT NULL
                    CHECK (char_length(name) BETWEEN 1 AND 100 AND discordsh.is_safe_text(name)),
    summary         TEXT NOT NULL
                    CHECK (char_length(summary) BETWEEN 1 AND 200 AND discordsh.is_safe_text(summary)),
    description     TEXT
                    CHECK (description IS NULL OR (char_length(description) <= 2000 AND discordsh.is_safe_text(description))),
    icon_url        TEXT CHECK (discordsh.is_safe_url(icon_url)),
    banner_url      TEXT CHECK (discordsh.is_safe_url(banner_url)),
    categories      SMALLINT[] NOT NULL DEFAULT '{}'
                    CHECK (discordsh.are_valid_categories(categories)),
    tags            TEXT[] NOT NULL DEFAULT '{}'
                    CHECK (discordsh.are_valid_tags(tags)),

    vote_count      BIGINT NOT NULL DEFAULT 0 CHECK (vote_count >= 0),
    status          SMALLINT NOT NULL DEFAULT 2 CHECK (status BETWEEN 0 AND 4),
    -- Set when our bot has confirmed the owner holds the guild or the app.
    verified_at     TIMESTAMPTZ,

    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ,
    bumped_at       TIMESTAMPTZ,

    UNIQUE (listing_id, kind)
);

COMMENT ON TABLE discordsh.listings IS
    'Directory listings: one row per server or bot, with its kind row in discordsh.servers or discordsh.bots';
COMMENT ON COLUMN discordsh.listings.categories IS
    'ServerCategory enum values: 1=gaming, 2=anime, 3=music, 4=tech, 5=art, 6=education, 7=social, 8=programming, 9=memes, 10=crypto, 11=roleplay, 12=nsfw';
COMMENT ON COLUMN discordsh.listings.status IS
    'ServerStatus: 0=unspecified, 1=active, 2=pending (default for new submissions), 3=hidden, 4=banned';

CREATE INDEX idx_discordsh_listings_feed_votes
    ON discordsh.listings (kind, vote_count DESC, created_at DESC)
    WHERE status = 1;
CREATE INDEX idx_discordsh_listings_feed_newest
    ON discordsh.listings (kind, created_at DESC)
    WHERE status = 1;
CREATE INDEX idx_discordsh_listings_feed_bumped
    ON discordsh.listings (kind, bumped_at DESC NULLS LAST)
    WHERE status = 1;
CREATE INDEX idx_discordsh_listings_categories
    ON discordsh.listings USING gin (categories)
    WHERE status = 1;
CREATE INDEX idx_discordsh_listings_tags
    ON discordsh.listings USING gin (tags)
    WHERE status = 1;
CREATE INDEX idx_discordsh_listings_owner
    ON discordsh.listings (owner_id);

-- Edits only: every vote updates vote_count, and that is not an edit.
CREATE TRIGGER trg_discordsh_listings_updated_at
    BEFORE UPDATE ON discordsh.listings
    FOR EACH ROW
    WHEN ((OLD.slug, OLD.name, OLD.summary, OLD.description, OLD.icon_url,
           OLD.banner_url, OLD.categories, OLD.tags)
          IS DISTINCT FROM
          (NEW.slug, NEW.name, NEW.summary, NEW.description, NEW.icon_url,
           NEW.banner_url, NEW.categories, NEW.tags))
    EXECUTE FUNCTION discordsh.trg_servers_updated_at();
CREATE TRIGGER trg_discordsh_listings_protect_timestamps
    BEFORE INSERT OR UPDATE ON discordsh.listings
    FOR EACH ROW EXECUTE FUNCTION discordsh.protect_timestamps();
CREATE TRIGGER trg_discordsh_listings_protect_columns
    BEFORE UPDATE ON discordsh.listings
    FOR EACH ROW EXECUTE FUNCTION discordsh.protect_listings_columns();

ALTER TABLE discordsh.listings ENABLE ROW LEVEL SECURITY;

CREATE POLICY service_role_full_access ON discordsh.listings
    FOR ALL TO service_role USING (true) WITH CHECK (true);

REVOKE ALL ON discordsh.listings FROM PUBLIC, anon, authenticated;
GRANT ALL ON discordsh.listings TO service_role;

-- ===========================================
-- TABLE: discordsh.servers — the kind row for a guild
-- ===========================================

CREATE TABLE IF NOT EXISTS discordsh.servers (
    server_id       TEXT PRIMARY KEY
                    CHECK (server_id ~ '^\d{17,20}$'),
    invite_code     TEXT NOT NULL
                    CHECK (invite_code ~ '^[a-zA-Z0-9_-]{2,32}$'),

    -- Refreshed by the bot and the invite lookup, protected from client writes
    member_count    BIGINT NOT NULL DEFAULT 0 CHECK (member_count >= 0),
    is_online       BOOLEAN NOT NULL DEFAULT false,
    kind            TEXT NOT NULL DEFAULT 'server'
                    CONSTRAINT servers_kind_server CHECK (kind = 'server'),

    CONSTRAINT servers_listing_fkey FOREIGN KEY (server_id, kind)
        REFERENCES discordsh.listings (listing_id, kind) ON DELETE CASCADE
);

COMMENT ON TABLE discordsh.servers IS
    'Server listings: the guild-only fields of a discordsh.listings row of kind server';
COMMENT ON COLUMN discordsh.servers.server_id IS 'Discord snowflake ID (17-20 digit string)';

-- An invite resolves to one guild, so a second server_id claiming it is
-- claiming someone else's guild, whatever either listing's status.
CREATE UNIQUE INDEX idx_discordsh_servers_invite_code
    ON discordsh.servers (invite_code);
CREATE INDEX idx_discordsh_servers_members
    ON discordsh.servers (member_count DESC);

CREATE TRIGGER trg_discordsh_servers_protect_columns
    BEFORE UPDATE ON discordsh.servers
    FOR EACH ROW EXECUTE FUNCTION discordsh.protect_servers_columns();

ALTER TABLE discordsh.servers ENABLE ROW LEVEL SECURITY;

CREATE POLICY service_role_full_access ON discordsh.servers
    FOR ALL TO service_role USING (true) WITH CHECK (true);

-- No INSERT or UPDATE policy for authenticated
REVOKE ALL ON discordsh.servers FROM PUBLIC, anon, authenticated;
GRANT ALL ON discordsh.servers TO service_role;

-- ===========================================
-- TABLE: discordsh.bots — the kind row for an application
-- ===========================================

CREATE TABLE IF NOT EXISTS discordsh.bots (
    bot_id              TEXT PRIMARY KEY,
    kind                TEXT NOT NULL DEFAULT 'bot'
                        CONSTRAINT bots_kind_bot CHECK (kind = 'bot'),

    -- The permissions integer the invite link asks for.
    invite_permissions  BIGINT NOT NULL DEFAULT 0 CHECK (invite_permissions >= 0),
    prefix              TEXT
                        CHECK (prefix IS NULL OR (char_length(prefix) BETWEEN 1 AND 16 AND discordsh.is_safe_text(prefix))),
    support_invite      TEXT
                        CHECK (support_invite IS NULL OR support_invite ~ '^[a-zA-Z0-9_-]{2,32}$'),
    website_url         TEXT CHECK (discordsh.is_safe_url(website_url)),
    source_url          TEXT CHECK (discordsh.is_safe_url(source_url)),

    -- Reported by the bot itself through the stats API.
    server_count        BIGINT NOT NULL DEFAULT 0 CHECK (server_count >= 0),
    shard_count         INTEGER NOT NULL DEFAULT 0 CHECK (shard_count >= 0),
    stats_at            TIMESTAMPTZ,

    CONSTRAINT bots_listing_fkey FOREIGN KEY (bot_id, kind)
        REFERENCES discordsh.listings (listing_id, kind) ON DELETE CASCADE
);

COMMENT ON TABLE discordsh.bots IS
    'Bot listings: the application-only fields of a discordsh.listings row of kind bot';

CREATE INDEX idx_discordsh_bots_servers
    ON discordsh.bots (server_count DESC);

CREATE TRIGGER trg_discordsh_bots_protect_columns
    BEFORE UPDATE ON discordsh.bots
    FOR EACH ROW EXECUTE FUNCTION discordsh.protect_bots_columns();

ALTER TABLE discordsh.bots ENABLE ROW LEVEL SECURITY;

CREATE POLICY service_role_full_access ON discordsh.bots
    FOR ALL TO service_role USING (true) WITH CHECK (true);

REVOKE ALL ON discordsh.bots FROM PUBLIC, anon, authenticated;
GRANT ALL ON discordsh.bots TO service_role;

-- ===========================================
-- SUBMIT + UPDATE: write the listing and its servers row together
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.service_submit_server(
    p_owner_id    UUID,
    p_server_id   TEXT,
    p_name        TEXT,
    p_summary     TEXT,
    p_invite_code TEXT,
    p_description TEXT DEFAULT NULL,
    p_icon_url    TEXT DEFAULT NULL,
    p_banner_url  TEXT DEFAULT NULL,
    p_categories  SMALLINT[] DEFAULT '{}',
    p_tags        TEXT[] DEFAULT '{}',
    p_slug        TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_unverified INTEGER;
BEGIN
    IF p_server_id IS NULL OR p_server_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid server ID format.'::TEXT;
        RETURN;
    END IF;

    IF p_invite_code IS NULL OR p_invite_code !~ '^[a-zA-Z0-9_-]{2,32}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid invite code format.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtext('submit:' || p_owner_id::text));

    SELECT count(*) INTO v_unverified
      FROM discordsh.listings l
     WHERE l.owner_id = p_owner_id
       AND l.verified_at IS NULL
       AND l.status IN (1, 2);

    IF v_unverified >= 5 THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'You have 5 unverified listings. Verify one before listing another.'::TEXT;
        RETURN;
    END IF;

    IF EXISTS (SELECT 1 FROM discordsh.listings l WHERE l.listing_id = p_server_id) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server already listed.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.listings (
        listing_id, kind, owner_id, slug, name, summary,
        description, icon_url, banner_url, categories, tags, status
    )
    VALUES (
        p_server_id, 'server', p_owner_id, p_slug, p_name, p_summary,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags, 1
    );

    INSERT INTO discordsh.servers (server_id, invite_code)
    VALUES (p_server_id, p_invite_code);

    RETURN QUERY SELECT true, p_server_id, 'Server listed.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Server ID, slug or invite code already in use.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_submit_server IS
    'Internal: submit a server listing with rate limit (max 5 pending per user).';

REVOKE ALL ON FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    TO service_role;
ALTER FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    OWNER TO service_role;

CREATE OR REPLACE FUNCTION discordsh.service_update_server(
    p_owner_id    UUID,
    p_server_id   TEXT,
    p_name        TEXT,
    p_summary     TEXT,
    p_invite_code TEXT,
    p_description TEXT DEFAULT NULL,
    p_icon_url    TEXT DEFAULT NULL,
    p_banner_url  TEXT DEFAULT NULL,
    p_categories  SMALLINT[] DEFAULT '{}',
    p_tags        TEXT[] DEFAULT '{}',
    p_slug        TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_current_owner UUID;
BEGIN
    IF p_server_id IS NULL OR p_server_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid server ID format.'::TEXT;
        RETURN;
    END IF;

    IF p_invite_code IS NULL OR p_invite_code !~ '^[a-zA-Z0-9_-]{2,32}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid invite code format.'::TEXT;
        RETURN;
    END IF;

    IF p_name IS NULL OR char_length(p_name) NOT BETWEEN 1 AND 100 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Name must be 1-100 characters.'::TEXT;
        RETURN;
    END IF;

    IF p_summary IS NULL OR char_length(p_summary) NOT BETWEEN 1 AND 200 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Summary must be 1-200 characters.'::TEXT;
        RETURN;
    END IF;

    IF p_description IS NOT NULL AND char_length(p_description) > 2000 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Description must be 2000 characters or fewer.'::TEXT;
        RETURN;
    END IF;

    IF NOT discordsh.is_safe_text(p_name) OR NOT discordsh.is_safe_text(p_summary) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Text contains invalid characters.'::TEXT;
        RETURN;
    END IF;

    IF p_description IS NOT NULL AND NOT discordsh.is_safe_text(p_description) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Description contains invalid characters.'::TEXT;
        RETURN;
    END IF;

    IF NOT discordsh.is_safe_url(p_icon_url) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid icon URL.'::TEXT;
        RETURN;
    END IF;

    IF NOT discordsh.is_safe_url(p_banner_url) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid banner URL.'::TEXT;
        RETURN;
    END IF;

    IF NOT discordsh.are_valid_categories(p_categories) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid categories.'::TEXT;
        RETURN;
    END IF;

    IF NOT discordsh.are_valid_tags(p_tags) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid tags.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtext('update:' || p_server_id));

    SELECT l.owner_id INTO v_current_owner
      FROM discordsh.listings l
     WHERE l.listing_id = p_server_id AND l.kind = 'server'
       FOR UPDATE;

    IF v_current_owner IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server not found.'::TEXT;
        RETURN;
    END IF;

    IF p_owner_id IS NULL OR v_current_owner <> p_owner_id THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not the server owner.'::TEXT;
        RETURN;
    END IF;

    -- A client that predates slugs leaves it out; that must not clear it.
    UPDATE discordsh.listings l
       SET slug        = coalesce(p_slug, l.slug),
           name        = p_name,
           summary     = p_summary,
           description = p_description,
           icon_url    = p_icon_url,
           banner_url  = p_banner_url,
           categories  = p_categories,
           tags        = p_tags
     WHERE l.listing_id = p_server_id
       AND l.owner_id = p_owner_id;

    UPDATE discordsh.servers s
       SET invite_code = p_invite_code
     WHERE s.server_id = p_server_id;

    RETURN QUERY SELECT true, p_server_id, 'Server updated.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Slug or invite code already in use by another listing.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_update_server IS
    'Internal: update server display fields with full validation. Verifies ownership.';

REVOKE ALL ON FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    TO service_role;
ALTER FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    OWNER TO service_role;

-- ===========================================
-- VERIFY: Discord says who owns the guild; that account takes it over
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.service_verify_server(
    p_server_id      TEXT,
    p_user_id        UUID,
    p_guild_owner_id TEXT,
    p_member_count   BIGINT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_discord_id TEXT;
    v_status     SMALLINT;
    v_owner      UUID;
    v_booking    TEXT;
BEGIN
    IF p_user_id IS NULL OR p_guild_owner_id IS NULL
       OR p_guild_owner_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid verification request.'::TEXT;
        RETURN;
    END IF;

    v_discord_id := profile.service_get_discord_provider_id(p_user_id);
    IF v_discord_id IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Sign in with Discord to verify a server.'::TEXT;
        RETURN;
    END IF;
    IF v_discord_id <> p_guild_owner_id THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Only the owner of this Discord server can verify it.'::TEXT;
        RETURN;
    END IF;

    SELECT l.status, l.owner_id INTO v_status, v_owner
      FROM discordsh.listings l
     WHERE l.listing_id = p_server_id AND l.kind = 'server'
       FOR UPDATE;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server not found.'::TEXT;
        RETURN;
    END IF;
    IF v_status = 4 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'This server is banned.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.listings l
       SET owner_id    = p_user_id,
           verified_at = NOW(),
           status      = CASE WHEN l.status = 2 THEN 1 ELSE l.status END
     WHERE l.listing_id = p_server_id;

    IF v_owner IS DISTINCT FROM p_user_id THEN
        DELETE FROM discordsh.listing_hooks h WHERE h.listing_id = p_server_id;
        DELETE FROM discordsh.guild_tokens gt WHERE gt.server_id = p_server_id;
        FOR v_booking IN
            SELECT b.booking_id FROM discordsh.ad_bookings b
             WHERE b.listing_id = p_server_id
               AND b.buyer_id <> p_user_id
               AND b.status IN ('pending', 'approved')
               AND b.first_week > discordsh.ad_this_week()
             ORDER BY b.buyer_id, b.booking_id
        LOOP
            PERFORM discordsh.ad_close(v_booking, 'cancelled', 'The listing changed owner.');
        END LOOP;
    END IF;

    UPDATE discordsh.servers s
       SET member_count = coalesce(p_member_count, s.member_count)
     WHERE s.server_id = p_server_id;

    RETURN QUERY SELECT true, p_server_id, 'Server verified.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT) IS
    'Internal: confirm the caller owns the guild Discord says they own, take the listing over and set it live. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT)
    TO service_role;
ALTER FUNCTION discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT)
    OWNER TO service_role;

-- ===========================================
-- VERIFICATION
-- ===========================================

DO $$
DECLARE
    schema_ok BOOLEAN;
    table_ok  BOOLEAN;
BEGIN
    PERFORM set_config('search_path', '', true);

    SELECT EXISTS(
        SELECT 1 FROM information_schema.schemata
        WHERE schema_name = 'discordsh'
    ) INTO schema_ok;

    SELECT EXISTS(
        SELECT 1 FROM information_schema.tables
        WHERE table_schema = 'discordsh' AND table_name = 'servers'
    ) AND EXISTS(
        SELECT 1 FROM information_schema.tables
        WHERE table_schema = 'discordsh' AND table_name IN ('listings', 'bots')
        HAVING count(*) = 2
    ) INTO table_ok;

    IF NOT schema_ok OR NOT table_ok THEN
        RAISE EXCEPTION 'discordsh.servers setup failed — schema: %, table: %', schema_ok, table_ok;
    END IF;

    -- Verify validation functions exist
    PERFORM 'discordsh.is_safe_text(text)'::regprocedure;
    PERFORM 'discordsh.is_safe_url(text)'::regprocedure;
    PERFORM 'discordsh.are_valid_tags(text[])'::regprocedure;
    PERFORM 'discordsh.are_valid_categories(smallint[])'::regprocedure;

    -- Verify trigger/protection functions exist
    PERFORM 'discordsh.trg_servers_updated_at()'::regprocedure;
    PERFORM 'discordsh.protect_timestamps()'::regprocedure;
    PERFORM 'discordsh.protect_servers_columns()'::regprocedure;
    PERFORM 'discordsh.protect_listings_columns()'::regprocedure;
    PERFORM 'discordsh.protect_bots_columns()'::regprocedure;

    -- Verify service functions exist
    PERFORM 'discordsh.service_submit_server(uuid, text, text, text, text, text, text, text, smallint[], text[], text)'::regprocedure;
    PERFORM 'discordsh.service_update_server(uuid, text, text, text, text, text, text, text, smallint[], text[], text)'::regprocedure;

    -- Verify anon CANNOT execute anything
    IF has_function_privilege('anon', 'discordsh.is_safe_text(text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'anon must NOT have execute on discordsh.is_safe_text';
    END IF;

    IF has_function_privilege('anon', 'discordsh.are_valid_categories(smallint[])', 'EXECUTE') THEN
        RAISE EXCEPTION 'anon must NOT have execute on discordsh.are_valid_categories';
    END IF;

    -- Verify authenticated CANNOT execute service functions directly
    IF has_function_privilege('authenticated', 'discordsh.service_submit_server(uuid, text, text, text, text, text, text, text, smallint[], text[], text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'authenticated must NOT have execute on discordsh.service_submit_server';
    END IF;

    IF has_function_privilege('authenticated', 'discordsh.service_update_server(uuid, text, text, text, text, text, text, text, smallint[], text[], text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'authenticated must NOT have execute on discordsh.service_update_server';
    END IF;

    -- Verify authenticated CANNOT insert or update directly
    IF has_table_privilege('authenticated', 'discordsh.servers', 'INSERT') THEN
        RAISE EXCEPTION 'authenticated must NOT have INSERT on discordsh.servers';
    END IF;

    IF has_table_privilege('authenticated', 'discordsh.servers', 'UPDATE') THEN
        RAISE EXCEPTION 'authenticated must NOT have UPDATE on discordsh.servers';
    END IF;

    IF has_table_privilege('authenticated', 'discordsh.listings', 'INSERT')
       OR has_table_privilege('authenticated', 'discordsh.listings', 'UPDATE')
       OR has_table_privilege('authenticated', 'discordsh.bots', 'INSERT')
       OR has_table_privilege('authenticated', 'discordsh.bots', 'UPDATE') THEN
        RAISE EXCEPTION 'authenticated must NOT write discordsh.listings or discordsh.bots directly';
    END IF;

    -- Verify ownership
    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.protect_timestamps()'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.protect_timestamps must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.protect_servers_columns()'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.protect_servers_columns must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.trg_servers_updated_at()'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.trg_servers_updated_at must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.service_submit_server(uuid, text, text, text, text, text, text, text, smallint[], text[], text)'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.service_submit_server must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.service_update_server(uuid, text, text, text, text, text, text, text, smallint[], text[], text)'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.service_update_server must be owned by service_role';
    END IF;

    RAISE NOTICE 'discordsh_servers.sql: schema, listings, servers and bots tables, submit + update functions verified successfully.';
END;
$$ LANGUAGE plpgsql;

COMMIT;

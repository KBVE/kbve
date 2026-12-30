-- migrate:up

-- ============================================================
-- DISCORDSH — servers and bots are both listings.
--
-- discordsh.listings holds what every listing shares: owner, slug,
-- display fields, status, the vote total and the timestamps. A server
-- or a bot is one row there plus one row in servers or bots, keyed by
-- the same snowflake. kind rides in the child's foreign key, so a
-- servers row can only hang off a listing of kind 'server'.
--
-- servers keeps its name and its server_id key, so guild_tokens and the
-- vault functions that reference it are untouched. The columns that
-- move up to listings are dropped from it.
--
-- votes stops replacing a voter's previous vote and keeps every one, so
-- a month can be counted. listing_vote_months is that count, kept by the
-- vote trigger: a month's board reads its rows and a new month starts at
-- zero with no reset job. listings.vote_count stays the all-time total.
-- Sorting by 'votes' now means this month.
--
-- The column guards ask current_user rather than auth.role(). A vote
-- cast by a signed-in user carries role authenticated in its JWT all the
-- way into the counter trigger, so the old guard froze vote_count and no
-- vote by a user ever counted. A client writing directly is current_user
-- anon or authenticated; a service function, owned by service_role, is not.
--
-- votes are no longer readable by anon or authenticated. discordsh is a
-- PostgREST schema and a vote row names its voter.
--
-- Bots get their table here; submitting one waits on the ownership check
-- and comes with it.
--
-- Source of truth: schemas/sql/schema/discordsh/discordsh_servers.sql,
--   discordsh_votes.sql, discordsh_list_servers.sql
-- Depends on: 20260228000000, 20260228230000, 20260302000000, 20260312183000
-- ============================================================

-- A write landing between the copy and the column drops would be lost.
LOCK TABLE discordsh.servers, discordsh.votes IN SHARE ROW EXCLUSIVE MODE;

-- ===========================================
-- LISTINGS
-- ===========================================

CREATE TABLE discordsh.listings (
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

INSERT INTO discordsh.listings (
    listing_id, kind, owner_id, name, summary, description, icon_url,
    banner_url, categories, tags, vote_count, status, created_at,
    updated_at, bumped_at
)
-- vote_count is recounted rather than copied: the old guard froze it.
SELECT s.server_id, 'server', s.owner_id, s.name, s.summary, s.description,
       s.icon_url, s.banner_url, s.categories, s.tags,
       (SELECT count(*) FROM discordsh.votes v WHERE v.server_id = s.server_id),
       s.status, s.created_at, s.updated_at, s.bumped_at
  FROM discordsh.servers s;

-- verify_guild_owner now asks for a confirmed owner. The only guild with
-- vault tokens before this is KBVE's own, so it starts confirmed; every
-- other listing waits for the bot.
UPDATE discordsh.listings l
   SET verified_at = NOW()
 WHERE EXISTS (SELECT 1 FROM discordsh.guild_tokens t WHERE t.server_id = l.listing_id);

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

CREATE OR REPLACE FUNCTION discordsh.protect_listings_columns()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF current_user NOT IN ('anon', 'authenticated') THEN RETURN NEW; END IF;

    NEW.listing_id  := OLD.listing_id;
    NEW.kind        := OLD.kind;
    NEW.owner_id    := OLD.owner_id;
    NEW.vote_count  := OLD.vote_count;
    NEW.status      := OLD.status;
    NEW.verified_at := OLD.verified_at;
    NEW.bumped_at   := OLD.bumped_at;

    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.protect_listings_columns() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.protect_listings_columns() TO service_role;
ALTER FUNCTION discordsh.protect_listings_columns() OWNER TO service_role;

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
CREATE POLICY public_select_active ON discordsh.listings
    FOR SELECT TO anon, authenticated
    USING (status = 1);

-- owner_id is an auth user id; an owner reads their own listings through
-- the service functions, not this table.
REVOKE ALL ON discordsh.listings FROM PUBLIC, anon, authenticated;
GRANT ALL ON discordsh.listings TO service_role;
GRANT SELECT (listing_id, kind, slug, name, summary, description, icon_url,
              banner_url, categories, tags, vote_count, status, verified_at,
              created_at, updated_at, bumped_at)
    ON discordsh.listings TO anon, authenticated;

-- ===========================================
-- SERVERS — the kind row for a guild
-- ===========================================

DROP POLICY anon_select_active ON discordsh.servers;
DROP POLICY authenticated_select_active_and_own ON discordsh.servers;

-- Their functions read columns that are about to go.
DROP TRIGGER trg_discordsh_servers_updated_at ON discordsh.servers;
DROP TRIGGER trg_discordsh_servers_protect_timestamps ON discordsh.servers;

ALTER TABLE discordsh.servers
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'server'
        CONSTRAINT servers_kind_server CHECK (kind = 'server'),
    ADD CONSTRAINT servers_listing_fkey FOREIGN KEY (server_id, kind)
        REFERENCES discordsh.listings (listing_id, kind) ON DELETE CASCADE;

-- Takes the status-filtered indexes, the owner index and the invite
-- index with it.
ALTER TABLE discordsh.servers
    DROP COLUMN owner_id,
    DROP COLUMN name,
    DROP COLUMN summary,
    DROP COLUMN description,
    DROP COLUMN icon_url,
    DROP COLUMN banner_url,
    DROP COLUMN categories,
    DROP COLUMN tags,
    DROP COLUMN vote_count,
    DROP COLUMN status,
    DROP COLUMN created_at,
    DROP COLUMN updated_at,
    DROP COLUMN bumped_at;

-- An invite resolves to one guild, so a second server_id claiming it is
-- claiming someone else's guild, whatever either listing's status.
CREATE UNIQUE INDEX idx_discordsh_servers_invite_code
    ON discordsh.servers (invite_code);
CREATE INDEX idx_discordsh_servers_members
    ON discordsh.servers (member_count DESC);

CREATE OR REPLACE FUNCTION discordsh.protect_servers_columns()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF current_user NOT IN ('anon', 'authenticated') THEN RETURN NEW; END IF;

    NEW.server_id    := OLD.server_id;
    NEW.member_count := OLD.member_count;
    NEW.is_online    := OLD.is_online;

    RETURN NEW;
END;
$$;

COMMENT ON TABLE discordsh.servers IS
    'Server listings: the guild-only fields of a discordsh.listings row of kind server';

CREATE POLICY public_select_active ON discordsh.servers
    FOR SELECT TO anon, authenticated
    USING (EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = servers.server_id AND l.status = 1
    ));

-- ===========================================
-- BOTS — the kind row for an application
-- ===========================================

CREATE TABLE discordsh.bots (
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

CREATE TRIGGER trg_discordsh_bots_protect_columns
    BEFORE UPDATE ON discordsh.bots
    FOR EACH ROW EXECUTE FUNCTION discordsh.protect_bots_columns();

ALTER TABLE discordsh.bots ENABLE ROW LEVEL SECURITY;

CREATE POLICY service_role_full_access ON discordsh.bots
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY public_select_active ON discordsh.bots
    FOR SELECT TO anon, authenticated
    USING (EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = bots.bot_id AND l.status = 1
    ));

REVOKE ALL ON discordsh.bots FROM PUBLIC, anon, authenticated;
GRANT ALL ON discordsh.bots TO service_role;
GRANT SELECT ON discordsh.bots TO anon, authenticated;

-- ===========================================
-- VOTES — every vote kept, against a listing
-- ===========================================

DROP POLICY anon_select_votes ON discordsh.votes;
DROP POLICY authenticated_select_votes ON discordsh.votes;
REVOKE ALL ON discordsh.votes FROM anon, authenticated;
-- The counters follow inserts and deletes; an edited or truncated vote
-- would leave them wrong.
REVOKE UPDATE, TRUNCATE ON discordsh.votes FROM service_role;

ALTER TABLE discordsh.votes DROP CONSTRAINT votes_server_id_fkey;
DROP INDEX discordsh.idx_discordsh_votes_user_server;
ALTER TABLE discordsh.votes RENAME COLUMN server_id TO listing_id;
ALTER TABLE discordsh.votes
    ADD CONSTRAINT votes_listing_id_fkey FOREIGN KEY (listing_id)
        REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE;

-- The cooldown lookup: a voter's latest vote for one listing.
CREATE INDEX idx_discordsh_votes_listing_user
    ON discordsh.votes (listing_id, user_id, created_at DESC);

COMMENT ON TABLE discordsh.votes IS
    'Every vote cast for a listing. 12h cooldown per listing + 50/day global cap enforced by service_cast_vote.';

CREATE TABLE discordsh.listing_vote_months (
    listing_id  TEXT NOT NULL REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    -- First day of the month, UTC.
    month       DATE NOT NULL
                CONSTRAINT listing_vote_months_first_day CHECK (extract(day FROM month) = 1),
    votes       BIGINT NOT NULL DEFAULT 0 CHECK (votes >= 0),
    PRIMARY KEY (listing_id, month)
);

COMMENT ON TABLE discordsh.listing_vote_months IS
    'Votes per listing per UTC month, kept by trg_votes_counter. The monthly board reads the current month.';

CREATE INDEX idx_discordsh_listing_vote_months_board
    ON discordsh.listing_vote_months (month, votes DESC);

INSERT INTO discordsh.listing_vote_months (listing_id, month, votes)
SELECT listing_id,
       date_trunc('month', created_at AT TIME ZONE 'UTC')::date,
       count(*)
  FROM discordsh.votes
 GROUP BY 1, 2;

ALTER TABLE discordsh.listing_vote_months ENABLE ROW LEVEL SECURITY;

CREATE POLICY service_role_full_access ON discordsh.listing_vote_months
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY public_select_active ON discordsh.listing_vote_months
    FOR SELECT TO anon, authenticated
    USING (EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = listing_vote_months.listing_id AND l.status = 1
    ));

REVOKE ALL ON discordsh.listing_vote_months FROM PUBLIC, anon, authenticated;
GRANT ALL ON discordsh.listing_vote_months TO service_role;
GRANT SELECT ON discordsh.listing_vote_months TO anon, authenticated;

CREATE OR REPLACE FUNCTION discordsh.trg_votes_counter()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        UPDATE discordsh.listings
           SET vote_count = vote_count + 1
         WHERE listing_id = NEW.listing_id;

        INSERT INTO discordsh.listing_vote_months (listing_id, month, votes)
        VALUES (NEW.listing_id,
                date_trunc('month', NEW.created_at AT TIME ZONE 'UTC')::date, 1)
        ON CONFLICT (listing_id, month)
        DO UPDATE SET votes = discordsh.listing_vote_months.votes + 1;
        RETURN NEW;
    ELSIF TG_OP = 'DELETE' THEN
        UPDATE discordsh.listings
           SET vote_count = GREATEST(vote_count - 1, 0)
         WHERE listing_id = OLD.listing_id;

        UPDATE discordsh.listing_vote_months
           SET votes = GREATEST(votes - 1, 0)
         WHERE listing_id = OLD.listing_id
           AND month = date_trunc('month', OLD.created_at AT TIME ZONE 'UTC')::date;
        RETURN OLD;
    END IF;
    RETURN NULL;
END;
$$;

-- ===========================================
-- VOTE FUNCTIONS — one path for both kinds
-- ===========================================

DROP FUNCTION discordsh.proxy_cast_vote(TEXT);
DROP FUNCTION discordsh.service_cast_vote(TEXT, UUID);

CREATE FUNCTION discordsh.service_cast_vote(
    p_listing_id TEXT,
    p_user_id    UUID
)
RETURNS TABLE(success BOOLEAN, vote_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_last_vote   TIMESTAMPTZ;
    v_daily_count INTEGER;
    v_id          TEXT;
BEGIN
    -- Per voter, not per (listing, voter): the daily cap spans listings.
    PERFORM pg_advisory_xact_lock(
        hashtextextended('discordsh:vote-user:' || p_user_id::text, 0)
    );

    IF NOT EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.status = 1
    ) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Listing not found or not active.'::TEXT;
        RETURN;
    END IF;

    SELECT v.created_at INTO v_last_vote
      FROM discordsh.votes v
     WHERE v.listing_id = p_listing_id AND v.user_id = p_user_id
     ORDER BY v.created_at DESC
     LIMIT 1;

    IF v_last_vote IS NOT NULL AND v_last_vote > NOW() - INTERVAL '12 hours' THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            ('Vote cooldown active. Try again after ' ||
             to_char(v_last_vote + INTERVAL '12 hours', 'HH24:MI UTC'))::TEXT;
        RETURN;
    END IF;

    SELECT count(*) INTO v_daily_count
      FROM discordsh.votes v
     WHERE v.user_id = p_user_id
       AND v.created_at > NOW() - INTERVAL '24 hours';

    IF v_daily_count >= 50 THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Daily vote limit reached (50 per 24 hours). Try again later.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.votes (listing_id, user_id)
    VALUES (p_listing_id, p_user_id)
    RETURNING id INTO v_id;

    RETURN QUERY SELECT true, v_id, 'Vote recorded.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_cast_vote IS
    'Internal: cast a vote for a server or bot listing with 12h per-listing cooldown + 50/day global cap. Advisory-locked. Called by proxy_cast_vote.';

REVOKE ALL ON FUNCTION discordsh.service_cast_vote(TEXT, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_cast_vote(TEXT, UUID) TO service_role;
ALTER FUNCTION discordsh.service_cast_vote(TEXT, UUID) OWNER TO service_role;

CREATE FUNCTION discordsh.proxy_cast_vote(
    p_listing_id TEXT
)
RETURNS TABLE(success BOOLEAN, vote_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_uid UUID;
BEGIN
    v_uid := auth.uid();
    IF v_uid IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    IF p_listing_id IS NULL OR p_listing_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid listing ID format.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT * FROM discordsh.service_cast_vote(p_listing_id, v_uid);
END;
$$;

COMMENT ON FUNCTION discordsh.proxy_cast_vote IS
    'Public: cast a vote for a server or bot listing. Validates input, derives user from JWT. Rate-limited.';

REVOKE ALL ON FUNCTION discordsh.proxy_cast_vote(TEXT) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION discordsh.proxy_cast_vote(TEXT) TO authenticated, service_role;
ALTER FUNCTION discordsh.proxy_cast_vote(TEXT) OWNER TO service_role;

-- ===========================================
-- SERVER FUNCTIONS — write the listing and its servers row together
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.verify_guild_owner(
    p_server_id TEXT,
    p_owner_id  UUID
)
RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    RETURN EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_server_id
           AND l.kind = 'server'
           AND l.owner_id = p_owner_id
           AND l.status <> 4
           -- A claim alone is not ownership: anyone can submit any guild id.
           AND l.verified_at IS NOT NULL
    );
END;
$$;

DROP FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[]);
DROP FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[]);

CREATE FUNCTION discordsh.service_submit_server(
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
    v_pending_count INTEGER;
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

    SELECT count(*) INTO v_pending_count
      FROM discordsh.listings l
     WHERE l.owner_id = p_owner_id AND l.status = 2;

    IF v_pending_count >= 5 THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Rate limit: max 5 pending submissions. Wait for review or remove a pending listing.'::TEXT;
        RETURN;
    END IF;

    IF EXISTS (SELECT 1 FROM discordsh.listings l WHERE l.listing_id = p_server_id) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server already listed.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.listings (
        listing_id, kind, owner_id, slug, name, summary,
        description, icon_url, banner_url, categories, tags
    )
    VALUES (
        p_server_id, 'server', p_owner_id, p_slug, p_name, p_summary,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags
    );

    INSERT INTO discordsh.servers (server_id, invite_code)
    VALUES (p_server_id, p_invite_code);

    RETURN QUERY SELECT true, p_server_id, 'Server submitted for review.'::TEXT;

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
    'Internal: submit a server listing with rate limit (max 5 pending per user). Called by proxy_submit_server.';

REVOKE ALL ON FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    TO service_role;
ALTER FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    OWNER TO service_role;

CREATE FUNCTION discordsh.proxy_submit_server(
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
    v_uid UUID;
BEGIN
    v_uid := auth.uid();
    IF v_uid IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT * FROM discordsh.service_submit_server(
        v_uid, p_server_id, p_name, p_summary, p_invite_code,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags, p_slug
    );
END;
$$;

COMMENT ON FUNCTION discordsh.proxy_submit_server IS
    'Public: submit a server for review. Derives owner from JWT. Rate-limited to 5 pending.';

REVOKE ALL ON FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    TO authenticated, service_role;
ALTER FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    OWNER TO service_role;

DROP FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[]);
DROP FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[]);

CREATE FUNCTION discordsh.service_update_server(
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
    'Internal: update server display fields with full validation. Verifies ownership. Called by proxy_update_server.';

REVOKE ALL ON FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    TO service_role;
ALTER FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    OWNER TO service_role;

CREATE FUNCTION discordsh.proxy_update_server(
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
    v_uid UUID;
BEGIN
    v_uid := auth.uid();
    IF v_uid IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT * FROM discordsh.service_update_server(
        v_uid, p_server_id, p_name, p_summary, p_invite_code,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags, p_slug
    );
END;
$$;

COMMENT ON FUNCTION discordsh.proxy_update_server IS
    'Public: update server display fields. Derives owner from JWT. Validates inputs and ownership.';

REVOKE ALL ON FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    TO authenticated, service_role;
ALTER FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)
    OWNER TO service_role;

-- ===========================================
-- LIST — 'votes' is this month's board; vote_count stays all-time
-- ===========================================

DROP FUNCTION public.proxy_list_servers(INTEGER, INTEGER, TEXT, SMALLINT);
DROP FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT);

CREATE FUNCTION discordsh.service_list_servers(
    p_limit    INTEGER  DEFAULT 24,
    p_page     INTEGER  DEFAULT 1,
    p_sort     TEXT     DEFAULT 'votes',
    p_category SMALLINT DEFAULT NULL
)
RETURNS TABLE(
    server_id    TEXT,
    slug         TEXT,
    name         TEXT,
    summary      TEXT,
    icon_url     TEXT,
    banner_url   TEXT,
    invite_code  TEXT,
    categories   SMALLINT[],
    tags         TEXT[],
    vote_count   BIGINT,
    month_votes  BIGINT,
    member_count BIGINT,
    is_online    BOOLEAN,
    total_count  BIGINT
)
LANGUAGE plpgsql
STABLE
SET search_path = ''
AS $$
DECLARE
    v_offset INT;
    v_total  BIGINT;
    v_month  DATE := date_trunc('month', NOW() AT TIME ZONE 'UTC')::date;
BEGIN
    p_limit := LEAST(GREATEST(p_limit, 1), 50);
    p_page  := LEAST(GREATEST(p_page, 1), 10000);
    v_offset := (p_page - 1) * p_limit;

    p_sort := lower(coalesce(p_sort, 'votes'));
    IF p_sort NOT IN ('votes', 'members', 'newest', 'bumped') THEN
        p_sort := 'votes';
    END IF;

    SELECT count(*)
      INTO v_total
      FROM discordsh.listings l
     WHERE l.kind = 'server'
       AND l.status = 1
       AND (p_category IS NULL OR l.categories @> ARRAY[p_category]);

    RETURN QUERY
    SELECT
        l.listing_id,
        l.slug,
        l.name,
        l.summary,
        l.icon_url,
        l.banner_url,
        s.invite_code,
        l.categories,
        l.tags,
        l.vote_count,
        coalesce(m.votes, 0),
        s.member_count,
        s.is_online,
        v_total
    FROM discordsh.listings l
    JOIN discordsh.servers s ON s.server_id = l.listing_id
    LEFT JOIN discordsh.listing_vote_months m
           ON m.listing_id = l.listing_id AND m.month = v_month
    WHERE l.kind = 'server'
      AND l.status = 1
      AND (p_category IS NULL OR l.categories @> ARRAY[p_category])
    ORDER BY
        CASE WHEN p_sort = 'votes'   THEN coalesce(m.votes, 0) END DESC NULLS LAST,
        CASE WHEN p_sort = 'votes'   THEN l.vote_count         END DESC NULLS LAST,
        CASE WHEN p_sort = 'members' THEN s.member_count       END DESC NULLS LAST,
        CASE WHEN p_sort = 'newest'  THEN l.created_at         END DESC NULLS LAST,
        CASE WHEN p_sort = 'bumped'  THEN l.bumped_at          END DESC NULLS LAST,
        l.created_at DESC,
        l.listing_id DESC
    LIMIT p_limit
    OFFSET v_offset;
END;
$$;

COMMENT ON FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) IS
    'Internal: paginated server listing with sort + category filter. votes sorts by this UTC month. Called by proxy_list_servers.';

REVOKE ALL ON FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) TO service_role;
ALTER FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) OWNER TO service_role;

CREATE FUNCTION public.proxy_list_servers(
    p_limit    INTEGER  DEFAULT 24,
    p_page     INTEGER  DEFAULT 1,
    p_sort     TEXT     DEFAULT 'votes',
    p_category SMALLINT DEFAULT NULL
)
RETURNS TABLE(
    server_id    TEXT,
    slug         TEXT,
    name         TEXT,
    summary      TEXT,
    icon_url     TEXT,
    banner_url   TEXT,
    invite_code  TEXT,
    categories   SMALLINT[],
    tags         TEXT[],
    vote_count   BIGINT,
    month_votes  BIGINT,
    member_count BIGINT,
    is_online    BOOLEAN,
    total_count  BIGINT
)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    RETURN QUERY
    SELECT *
      FROM discordsh.service_list_servers(p_limit, p_page, p_sort, p_category);
END;
$$;

COMMENT ON FUNCTION public.proxy_list_servers IS
    'Public: paginated server directory listing. Delegates to discordsh.service_list_servers.';

REVOKE ALL ON FUNCTION public.proxy_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) TO service_role;
ALTER FUNCTION public.proxy_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) OWNER TO service_role;

-- migrate:down

-- Bot listings and every vote but each voter's latest per listing do not
-- survive: the old shape has nowhere to hold them.

DROP FUNCTION public.proxy_list_servers(INTEGER, INTEGER, TEXT, SMALLINT);
DROP FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT);
DROP FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT);
DROP FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT);
DROP FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT);
DROP FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT);
DROP FUNCTION discordsh.proxy_cast_vote(TEXT);
DROP FUNCTION discordsh.service_cast_vote(TEXT, UUID);

DELETE FROM discordsh.listings WHERE kind = 'bot';
DROP TABLE discordsh.bots;
DROP FUNCTION discordsh.protect_bots_columns();

-- votes: back to one row per voter per server

DROP TRIGGER trg_discordsh_votes_counter ON discordsh.votes;
GRANT UPDATE, TRUNCATE ON discordsh.votes TO service_role;
DROP TABLE discordsh.listing_vote_months;

DELETE FROM discordsh.votes v
 USING discordsh.votes newer
 WHERE newer.listing_id = v.listing_id
   AND newer.user_id = v.user_id
   AND (newer.created_at, newer.id) > (v.created_at, v.id);

DROP INDEX discordsh.idx_discordsh_votes_listing_user;
ALTER TABLE discordsh.votes DROP CONSTRAINT votes_listing_id_fkey;
ALTER TABLE discordsh.votes RENAME COLUMN listing_id TO server_id;

COMMENT ON TABLE discordsh.votes IS
    'User votes for servers. 12h cooldown per server + 50/day global cap enforced by service_cast_vote.';

-- servers: the shared columns come back down

DROP POLICY public_select_active ON discordsh.servers;
DROP INDEX discordsh.idx_discordsh_servers_members;
DROP INDEX discordsh.idx_discordsh_servers_invite_code;

ALTER TABLE discordsh.servers
    ADD COLUMN owner_id    UUID,
    ADD COLUMN name        TEXT,
    ADD COLUMN summary     TEXT,
    ADD COLUMN description TEXT,
    ADD COLUMN icon_url    TEXT,
    ADD COLUMN banner_url  TEXT,
    ADD COLUMN categories  SMALLINT[] NOT NULL DEFAULT '{}',
    ADD COLUMN tags        TEXT[] NOT NULL DEFAULT '{}',
    ADD COLUMN vote_count  BIGINT NOT NULL DEFAULT 0,
    ADD COLUMN status      SMALLINT NOT NULL DEFAULT 2,
    ADD COLUMN created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    ADD COLUMN updated_at  TIMESTAMPTZ,
    ADD COLUMN bumped_at   TIMESTAMPTZ;

UPDATE discordsh.servers s
   SET owner_id    = l.owner_id,
       name        = l.name,
       summary     = l.summary,
       description = l.description,
       icon_url    = l.icon_url,
       banner_url  = l.banner_url,
       categories  = l.categories,
       tags        = l.tags,
       vote_count  = (SELECT count(*) FROM discordsh.votes v WHERE v.server_id = s.server_id),
       status      = l.status,
       created_at  = l.created_at,
       updated_at  = l.updated_at,
       bumped_at   = l.bumped_at
  FROM discordsh.listings l
 WHERE l.listing_id = s.server_id;

ALTER TABLE discordsh.servers
    DROP CONSTRAINT servers_listing_fkey,
    DROP COLUMN kind,
    ALTER COLUMN owner_id SET NOT NULL,
    ALTER COLUMN name SET NOT NULL,
    ALTER COLUMN summary SET NOT NULL,
    ADD CONSTRAINT servers_owner_id_fkey FOREIGN KEY (owner_id) REFERENCES auth.users(id) ON DELETE CASCADE,
    ADD CONSTRAINT servers_name_check CHECK (char_length(name) BETWEEN 1 AND 100 AND discordsh.is_safe_text(name)),
    ADD CONSTRAINT servers_summary_check CHECK (char_length(summary) BETWEEN 1 AND 200 AND discordsh.is_safe_text(summary)),
    ADD CONSTRAINT servers_description_check CHECK (description IS NULL OR (char_length(description) <= 2000 AND discordsh.is_safe_text(description))),
    ADD CONSTRAINT servers_icon_url_check CHECK (discordsh.is_safe_url(icon_url)),
    ADD CONSTRAINT servers_banner_url_check CHECK (discordsh.is_safe_url(banner_url)),
    ADD CONSTRAINT servers_categories_check CHECK (discordsh.are_valid_categories(categories)),
    ADD CONSTRAINT servers_tags_check CHECK (discordsh.are_valid_tags(tags)),
    ADD CONSTRAINT servers_vote_count_check CHECK (vote_count >= 0),
    ADD CONSTRAINT servers_status_check CHECK (status BETWEEN 0 AND 4);

COMMENT ON TABLE discordsh.servers IS 'Discord server directory listings';
COMMENT ON COLUMN discordsh.servers.server_id IS 'Discord snowflake ID (17-20 digit string)';
COMMENT ON COLUMN discordsh.servers.categories IS
    'ServerCategory enum values: 1=gaming, 2=anime, 3=music, 4=tech, 5=art, 6=education, 7=social, 8=programming, 9=memes, 10=crypto, 11=roleplay, 12=nsfw';
COMMENT ON COLUMN discordsh.servers.status IS
    'ServerStatus: 0=unspecified, 1=active, 2=pending (default for new submissions), 3=hidden, 4=banned';

CREATE INDEX idx_discordsh_servers_feed_votes
    ON discordsh.servers (vote_count DESC, created_at DESC) WHERE status = 1;
CREATE INDEX idx_discordsh_servers_feed_members
    ON discordsh.servers (member_count DESC, created_at DESC) WHERE status = 1;
CREATE INDEX idx_discordsh_servers_feed_newest
    ON discordsh.servers (created_at DESC) WHERE status = 1;
CREATE INDEX idx_discordsh_servers_feed_bumped
    ON discordsh.servers (bumped_at DESC NULLS LAST) WHERE status = 1;
CREATE INDEX idx_discordsh_servers_categories
    ON discordsh.servers USING gin (categories) WHERE status = 1;
CREATE INDEX idx_discordsh_servers_tags
    ON discordsh.servers USING gin (tags) WHERE status = 1;
CREATE INDEX idx_discordsh_servers_owner
    ON discordsh.servers (owner_id);
CREATE UNIQUE INDEX idx_discordsh_servers_invite_code
    ON discordsh.servers (invite_code) WHERE status = 1;

CREATE OR REPLACE FUNCTION discordsh.protect_servers_columns()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF auth.role() = 'service_role' THEN RETURN NEW; END IF;

    -- Freeze identity (no self-transfer of ownership)
    NEW.owner_id     := OLD.owner_id;

    -- Freeze counters and bot-managed fields
    NEW.vote_count   := OLD.vote_count;
    NEW.member_count := OLD.member_count;
    NEW.is_online    := OLD.is_online;
    NEW.bumped_at    := OLD.bumped_at;

    -- Freeze status (only service/admin can moderate)
    NEW.status       := OLD.status;

    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_discordsh_servers_updated_at
    BEFORE UPDATE ON discordsh.servers
    FOR EACH ROW EXECUTE FUNCTION discordsh.trg_servers_updated_at();
CREATE TRIGGER trg_discordsh_servers_protect_timestamps
    BEFORE INSERT OR UPDATE ON discordsh.servers
    FOR EACH ROW EXECUTE FUNCTION discordsh.protect_timestamps();

CREATE POLICY anon_select_active ON discordsh.servers
    FOR SELECT TO anon
    USING (status = 1);
CREATE POLICY authenticated_select_active_and_own ON discordsh.servers
    FOR SELECT TO authenticated
    USING (status = 1 OR owner_id = (SELECT auth.uid()));

ALTER TABLE discordsh.votes
    ADD CONSTRAINT votes_server_id_fkey FOREIGN KEY (server_id)
        REFERENCES discordsh.servers(server_id) ON DELETE CASCADE;
CREATE UNIQUE INDEX idx_discordsh_votes_user_server
    ON discordsh.votes (server_id, user_id);

CREATE POLICY anon_select_votes ON discordsh.votes
    FOR SELECT TO anon USING (true);
CREATE POLICY authenticated_select_votes ON discordsh.votes
    FOR SELECT TO authenticated USING (true);
GRANT SELECT ON discordsh.votes TO anon, authenticated;

CREATE OR REPLACE FUNCTION discordsh.trg_votes_counter()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        UPDATE discordsh.servers
        SET vote_count = vote_count + 1
        WHERE server_id = NEW.server_id;
        RETURN NEW;
    ELSIF TG_OP = 'DELETE' THEN
        UPDATE discordsh.servers
        SET vote_count = GREATEST(vote_count - 1, 0)
        WHERE server_id = OLD.server_id;
        RETURN OLD;
    END IF;
    RETURN NULL;
END;
$$;

CREATE TRIGGER trg_discordsh_votes_counter
    AFTER INSERT OR DELETE ON discordsh.votes
    FOR EACH ROW EXECUTE FUNCTION discordsh.trg_votes_counter();

CREATE OR REPLACE FUNCTION discordsh.verify_guild_owner(
    p_server_id TEXT,
    p_owner_id  UUID
)
RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    RETURN EXISTS (
        SELECT 1 FROM discordsh.servers s
        WHERE s.server_id = p_server_id
          AND s.owner_id  = p_owner_id
          AND s.status <> 4  -- Reject banned servers
    );
END;
$$;

DROP TABLE discordsh.listings;
DROP FUNCTION discordsh.protect_listings_columns();

-- functions as 20260228000000, 20260228230000 and 20260312183000 left them

CREATE FUNCTION discordsh.service_cast_vote(
    p_server_id TEXT,
    p_user_id   UUID
)
RETURNS TABLE(success BOOLEAN, vote_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_last_vote TIMESTAMPTZ;
    v_daily_count INTEGER;
    v_id TEXT;
BEGIN
    -- Advisory lock: serialize votes per (server, user) pair
    PERFORM pg_advisory_xact_lock(
        hashtext(p_server_id),
        hashtext(p_user_id::text)
    );

    -- Verify server exists and is active (status = 1)
    IF NOT EXISTS (
        SELECT 1 FROM discordsh.servers s
        WHERE s.server_id = p_server_id AND s.status = 1
    ) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server not found or not active.'::TEXT;
        RETURN;
    END IF;

    -- Rate limit 1: per-server cooldown (12 hours)
    SELECT v.created_at INTO v_last_vote
    FROM discordsh.votes v
    WHERE v.server_id = p_server_id AND v.user_id = p_user_id
    ORDER BY v.created_at DESC
    LIMIT 1;

    IF v_last_vote IS NOT NULL AND v_last_vote > NOW() - INTERVAL '12 hours' THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            ('Vote cooldown active. Try again after ' ||
             to_char(v_last_vote + INTERVAL '12 hours', 'HH24:MI UTC'))::TEXT;
        RETURN;
    END IF;

    -- Rate limit 2: daily cap (50 votes per user per 24h rolling window)
    SELECT count(*) INTO v_daily_count
    FROM discordsh.votes v
    WHERE v.user_id = p_user_id
      AND v.created_at > NOW() - INTERVAL '24 hours';

    IF v_daily_count >= 50 THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Daily vote limit reached (50 per 24 hours). Try again later.'::TEXT;
        RETURN;
    END IF;

    -- Delete existing vote for this server (replace model)
    DELETE FROM discordsh.votes v
    WHERE v.server_id = p_server_id AND v.user_id = p_user_id;

    -- Insert new vote
    INSERT INTO discordsh.votes (server_id, user_id)
    VALUES (p_server_id, p_user_id)
    RETURNING id INTO v_id;

    RETURN QUERY SELECT true, v_id, 'Vote recorded.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_cast_vote IS
    'Internal: cast a vote with 12h per-server cooldown + 50/day global cap. Advisory-locked. Called by proxy_cast_vote.';

REVOKE ALL ON FUNCTION discordsh.service_cast_vote(TEXT, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_cast_vote(TEXT, UUID) TO service_role;
ALTER FUNCTION discordsh.service_cast_vote(TEXT, UUID) OWNER TO service_role;

CREATE FUNCTION discordsh.proxy_cast_vote(
    p_server_id TEXT
)
RETURNS TABLE(success BOOLEAN, vote_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_uid UUID;
BEGIN
    v_uid := auth.uid();
    IF v_uid IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    -- Input validation: server_id must be a Discord snowflake
    IF p_server_id IS NULL OR p_server_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid server ID format.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT * FROM discordsh.service_cast_vote(p_server_id, v_uid);
END;
$$;

COMMENT ON FUNCTION discordsh.proxy_cast_vote IS
    'Public: cast a vote for a server. Validates input, derives user from JWT. Rate-limited.';

REVOKE ALL ON FUNCTION discordsh.proxy_cast_vote(TEXT) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION discordsh.proxy_cast_vote(TEXT) TO authenticated, service_role;
ALTER FUNCTION discordsh.proxy_cast_vote(TEXT) OWNER TO service_role;

CREATE FUNCTION discordsh.service_submit_server(
    p_owner_id    UUID,
    p_server_id   TEXT,
    p_name        TEXT,
    p_summary     TEXT,
    p_invite_code TEXT,
    p_description TEXT DEFAULT NULL,
    p_icon_url    TEXT DEFAULT NULL,
    p_banner_url  TEXT DEFAULT NULL,
    p_categories  SMALLINT[] DEFAULT '{}',
    p_tags        TEXT[] DEFAULT '{}'
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_pending_count INTEGER;
BEGIN
    -- Validate server_id format (Discord snowflake)
    IF p_server_id IS NULL OR p_server_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid server ID format.'::TEXT;
        RETURN;
    END IF;

    -- Validate invite_code format
    IF p_invite_code IS NULL OR p_invite_code !~ '^[a-zA-Z0-9_-]{2,32}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid invite code format.'::TEXT;
        RETURN;
    END IF;

    -- Serialize on owner to prevent race condition on rate limit check
    PERFORM pg_advisory_xact_lock(hashtext('submit:' || p_owner_id::text));

    -- Rate limit: max 5 pending (status=2) servers per user
    SELECT count(*) INTO v_pending_count
    FROM discordsh.servers s
    WHERE s.owner_id = p_owner_id AND s.status = 2;

    IF v_pending_count >= 5 THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Rate limit: max 5 pending server submissions. Wait for review or remove a pending server.'::TEXT;
        RETURN;
    END IF;

    -- Check for duplicate server_id
    IF EXISTS (SELECT 1 FROM discordsh.servers s WHERE s.server_id = p_server_id) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server already listed.'::TEXT;
        RETURN;
    END IF;

    -- Insert (status defaults to 2 = pending)
    INSERT INTO discordsh.servers (
        server_id, owner_id, name, summary, invite_code,
        description, icon_url, banner_url, categories, tags
    )
    VALUES (
        p_server_id, p_owner_id, p_name, p_summary, p_invite_code,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags
    );

    RETURN QUERY SELECT true, p_server_id, 'Server submitted for review.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Server ID or invite code already in use.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_submit_server IS
    'Internal: submit a server with rate limit (max 5 pending per user). Called by proxy_submit_server.';

REVOKE ALL ON FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    TO service_role;
ALTER FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    OWNER TO service_role;

CREATE FUNCTION discordsh.proxy_submit_server(
    p_server_id   TEXT,
    p_name        TEXT,
    p_summary     TEXT,
    p_invite_code TEXT,
    p_description TEXT DEFAULT NULL,
    p_icon_url    TEXT DEFAULT NULL,
    p_banner_url  TEXT DEFAULT NULL,
    p_categories  SMALLINT[] DEFAULT '{}',
    p_tags        TEXT[] DEFAULT '{}'
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_uid UUID;
BEGIN
    v_uid := auth.uid();
    IF v_uid IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT * FROM discordsh.service_submit_server(
        v_uid, p_server_id, p_name, p_summary, p_invite_code,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags
    );
END;
$$;

COMMENT ON FUNCTION discordsh.proxy_submit_server IS
    'Public: submit a server for review. Derives owner from JWT. Rate-limited to 5 pending.';

REVOKE ALL ON FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    TO authenticated, service_role;
ALTER FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    OWNER TO service_role;

CREATE FUNCTION discordsh.service_update_server(
    p_owner_id    UUID,
    p_server_id   TEXT,
    p_name        TEXT,
    p_summary     TEXT,
    p_invite_code TEXT,
    p_description TEXT DEFAULT NULL,
    p_icon_url    TEXT DEFAULT NULL,
    p_banner_url  TEXT DEFAULT NULL,
    p_categories  SMALLINT[] DEFAULT '{}',
    p_tags        TEXT[] DEFAULT '{}'
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_current_owner UUID;
BEGIN
    -- Validate server_id format (Discord snowflake)
    IF p_server_id IS NULL OR p_server_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid server ID format.'::TEXT;
        RETURN;
    END IF;

    -- Validate invite_code format
    IF p_invite_code IS NULL OR p_invite_code !~ '^[a-zA-Z0-9_-]{2,32}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid invite code format.'::TEXT;
        RETURN;
    END IF;

    -- Validate required text fields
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

    -- Text safety validation
    IF NOT discordsh.is_safe_text(p_name) OR NOT discordsh.is_safe_text(p_summary) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Text contains invalid characters.'::TEXT;
        RETURN;
    END IF;

    IF p_description IS NOT NULL AND NOT discordsh.is_safe_text(p_description) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Description contains invalid characters.'::TEXT;
        RETURN;
    END IF;

    -- URL validation
    IF NOT discordsh.is_safe_url(p_icon_url) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid icon URL.'::TEXT;
        RETURN;
    END IF;

    IF NOT discordsh.is_safe_url(p_banner_url) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid banner URL.'::TEXT;
        RETURN;
    END IF;

    -- Category/tag validation
    IF NOT discordsh.are_valid_categories(p_categories) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid categories.'::TEXT;
        RETURN;
    END IF;

    IF NOT discordsh.are_valid_tags(p_tags) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid tags.'::TEXT;
        RETURN;
    END IF;

    -- Advisory lock on server to prevent concurrent updates
    PERFORM pg_advisory_xact_lock(hashtext('update:' || p_server_id));

    -- Verify server exists and check ownership
    SELECT s.owner_id INTO v_current_owner
    FROM discordsh.servers s
    WHERE s.server_id = p_server_id;

    IF v_current_owner IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server not found.'::TEXT;
        RETURN;
    END IF;

    IF v_current_owner <> p_owner_id THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not the server owner.'::TEXT;
        RETURN;
    END IF;

    -- Update display fields only (status, counters, owner_id, bumped_at, is_online untouched)
    UPDATE discordsh.servers s
    SET name        = p_name,
        summary     = p_summary,
        invite_code = p_invite_code,
        description = p_description,
        icon_url    = p_icon_url,
        banner_url  = p_banner_url,
        categories  = p_categories,
        tags        = p_tags
    WHERE s.server_id = p_server_id;

    RETURN QUERY SELECT true, p_server_id, 'Server updated.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Invite code already in use by another server.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_update_server IS
    'Internal: update server display fields with full validation. Verifies ownership. Called by proxy_update_server.';

REVOKE ALL ON FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    TO service_role;
ALTER FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    OWNER TO service_role;

CREATE FUNCTION discordsh.proxy_update_server(
    p_server_id   TEXT,
    p_name        TEXT,
    p_summary     TEXT,
    p_invite_code TEXT,
    p_description TEXT DEFAULT NULL,
    p_icon_url    TEXT DEFAULT NULL,
    p_banner_url  TEXT DEFAULT NULL,
    p_categories  SMALLINT[] DEFAULT '{}',
    p_tags        TEXT[] DEFAULT '{}'
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_uid UUID;
BEGIN
    v_uid := auth.uid();
    IF v_uid IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT * FROM discordsh.service_update_server(
        v_uid, p_server_id, p_name, p_summary, p_invite_code,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags
    );
END;
$$;

COMMENT ON FUNCTION discordsh.proxy_update_server IS
    'Public: update server display fields. Derives owner from JWT. Validates inputs and ownership.';

REVOKE ALL ON FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    TO authenticated, service_role;
ALTER FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[])
    OWNER TO service_role;

CREATE FUNCTION discordsh.service_list_servers(
    p_limit    INTEGER  DEFAULT 24,
    p_page     INTEGER  DEFAULT 1,
    p_sort     TEXT     DEFAULT 'votes',
    p_category SMALLINT DEFAULT NULL
)
RETURNS TABLE(
    server_id    TEXT,
    name         TEXT,
    summary      TEXT,
    icon_url     TEXT,
    banner_url   TEXT,
    invite_code  TEXT,
    categories   SMALLINT[],
    tags         TEXT[],
    vote_count   BIGINT,
    member_count BIGINT,
    is_online    BOOLEAN,
    total_count  BIGINT
)
LANGUAGE plpgsql
SET search_path = ''
AS $$
DECLARE
    v_offset INT;
    v_total  BIGINT;
BEGIN
    -- Clamp inputs
    p_limit := LEAST(GREATEST(p_limit, 1), 50);
    p_page  := LEAST(GREATEST(p_page, 1), 10000);
    v_offset := (p_page - 1) * p_limit;

    -- Normalize and validate sort
    p_sort := lower(coalesce(p_sort, 'votes'));
    IF p_sort NOT IN ('votes', 'members', 'newest', 'bumped') THEN
        p_sort := 'votes';
    END IF;

    -- Count total matching rows (status = 1 = active)
    IF p_category IS NOT NULL THEN
        SELECT count(*)
          INTO v_total
          FROM discordsh.servers s
         WHERE s.status = 1
           AND p_category = ANY(s.categories);
    ELSE
        SELECT count(*)
          INTO v_total
          FROM discordsh.servers s
         WHERE s.status = 1;
    END IF;

    RETURN QUERY
    SELECT
        s.server_id,
        s.name,
        s.summary,
        s.icon_url,
        s.banner_url,
        s.invite_code,
        s.categories,
        s.tags,
        s.vote_count,
        s.member_count,
        s.is_online,
        v_total AS total_count
    FROM discordsh.servers s
    WHERE s.status = 1
      AND (p_category IS NULL OR p_category = ANY(s.categories))
    ORDER BY
        CASE WHEN p_sort = 'votes'   THEN s.vote_count   END DESC NULLS LAST,
        CASE WHEN p_sort = 'members' THEN s.member_count  END DESC NULLS LAST,
        CASE WHEN p_sort = 'newest'  THEN s.created_at    END DESC NULLS LAST,
        CASE WHEN p_sort = 'bumped'  THEN s.bumped_at     END DESC NULLS LAST,
        s.created_at DESC,
        s.server_id DESC
    LIMIT p_limit
    OFFSET v_offset;
END;
$$;

COMMENT ON FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) IS
    'Internal: paginated server listing with sort + category filter. Called by proxy_list_servers.';

REVOKE ALL ON FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) TO service_role;
ALTER FUNCTION discordsh.service_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) OWNER TO service_role;

CREATE FUNCTION public.proxy_list_servers(
    p_limit    INTEGER  DEFAULT 24,
    p_page     INTEGER  DEFAULT 1,
    p_sort     TEXT     DEFAULT 'votes',
    p_category SMALLINT DEFAULT NULL
)
RETURNS TABLE(
    server_id    TEXT,
    name         TEXT,
    summary      TEXT,
    icon_url     TEXT,
    banner_url   TEXT,
    invite_code  TEXT,
    categories   SMALLINT[],
    tags         TEXT[],
    vote_count   BIGINT,
    member_count BIGINT,
    is_online    BOOLEAN,
    total_count  BIGINT
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    RETURN QUERY
    SELECT *
      FROM discordsh.service_list_servers(p_limit, p_page, p_sort, p_category);
END;
$$;

COMMENT ON FUNCTION public.proxy_list_servers IS
    'Public: paginated server directory listing. Delegates to discordsh.service_list_servers.';

REVOKE ALL ON FUNCTION public.proxy_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) TO service_role;
ALTER FUNCTION public.proxy_list_servers(INTEGER, INTEGER, TEXT, SMALLINT) OWNER TO service_role;

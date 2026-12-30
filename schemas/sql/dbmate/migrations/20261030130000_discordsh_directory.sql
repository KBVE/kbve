-- migrate:up

-- ============================================================
-- DISCORDSH — what a directory needs past a list of cards.
--
-- Everything here is reached through kbve-ballot with the service role;
-- none of it is granted to anon or authenticated, so a rule lives in one
-- function and not also in a policy.
--
--   search      a generated tsvector on listings, prefix-matched, so
--               "anim" finds anime as it is typed
--   language    one ISO 639-1 code per listing, a filter
--   featured    featured_until, set by staff; a listing is featured while
--               it is in the future
--   nsfw        category 12 is left out of every list unless asked for,
--               so the age gate is the caller's and the default is safe
--   bumps       anyone signed in can bump a live listing once per 2h;
--               every bump is kept, which is what caps a bumper at 10 a day
--   refresh     the bot re-reads each guild's invite; three dead reads in a
--               row drop the listing out of the lists until its owner gives
--               a new invite
--   stats       views, joins, votes and bumps per listing per UTC day
--   favorites   per user
--   reviews     one per voter per listing, with one owner reply; only
--               someone who has voted for a listing can review it
--   reports     one open report per reporter per listing, worked by staff;
--               every staff action lands in moderation_log
--   hooks       a webhook told of every vote, and the secret that signs it.
--               The same secret is a bot's key for posting its own stats.
--   reminders   opt-in per listing; due 12h after the voter's last vote,
--               once per vote, and not for a vote older than a week
--   bots        submitted pending, made live by staff: Discord will not say
--               who owns an application to anyone but its owner
--
-- service_list_listings is the one list for both kinds and every filter;
-- service_list_servers stays for the release that still calls it.
--
-- Source of truth: schemas/sql/schema/discordsh/discordsh_directory.sql
-- Depends on: 20261028120000, 20261030120000
-- ============================================================

-- ===========================================
-- LISTINGS — language, featured, search
-- ===========================================

-- A wrapper because array_to_string is only stable, and a generated
-- column must be immutable: tags are text, so the output never varies.
CREATE FUNCTION discordsh.listing_search_doc(
    p_name        TEXT,
    p_summary     TEXT,
    p_description TEXT,
    p_tags        TEXT[]
)
RETURNS tsvector
LANGUAGE sql
IMMUTABLE
PARALLEL SAFE
SET search_path = ''
AS $$
    SELECT setweight(to_tsvector('simple'::regconfig, coalesce(p_name, '')), 'A')
        || setweight(to_tsvector('simple'::regconfig,
                                 replace(array_to_string(coalesce(p_tags, '{}'::text[]), ' '), '-', ' ')), 'A')
        || setweight(to_tsvector('simple'::regconfig, coalesce(p_summary, '')), 'B')
        || setweight(to_tsvector('simple'::regconfig, coalesce(p_description, '')), 'C')
$$;

REVOKE ALL ON FUNCTION discordsh.listing_search_doc(TEXT, TEXT, TEXT, TEXT[]) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.listing_search_doc(TEXT, TEXT, TEXT, TEXT[]) TO service_role;
ALTER FUNCTION discordsh.listing_search_doc(TEXT, TEXT, TEXT, TEXT[]) OWNER TO service_role;

-- Every word a prefix, all of them required. Words are cut to letters and
-- digits before they reach to_tsquery, so nothing typed is query syntax.
CREATE FUNCTION discordsh.listing_search_query(p_query TEXT)
RETURNS tsquery
LANGUAGE sql
IMMUTABLE
PARALLEL SAFE
SET search_path = ''
AS $$
    SELECT to_tsquery('simple'::regconfig, string_agg(w || ':*', ' & '))
      FROM (
          SELECT w
            FROM regexp_split_to_table(lower(left(coalesce(p_query, ''), 100)), '[^[:alnum:]]+') AS w
           WHERE w <> ''
           LIMIT 8
      ) words
$$;

REVOKE ALL ON FUNCTION discordsh.listing_search_query(TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.listing_search_query(TEXT) TO service_role;
ALTER FUNCTION discordsh.listing_search_query(TEXT) OWNER TO service_role;

ALTER TABLE discordsh.listings
    ADD COLUMN language TEXT
        CONSTRAINT listings_language_valid CHECK (language ~ '^[a-z]{2}$'),
    ADD COLUMN featured_until TIMESTAMPTZ,
    ADD COLUMN search tsvector
        GENERATED ALWAYS AS (discordsh.listing_search_doc(name, summary, description, tags)) STORED;

COMMENT ON COLUMN discordsh.listings.language IS
    'ISO 639-1 code of the language the listing is run in, or NULL';
COMMENT ON COLUMN discordsh.listings.featured_until IS
    'Featured while in the future. Set by staff only.';

CREATE INDEX idx_discordsh_listings_search
    ON discordsh.listings USING gin (search)
    WHERE status = 1;
CREATE INDEX idx_discordsh_listings_language
    ON discordsh.listings (kind, language)
    WHERE status = 1;
CREATE INDEX idx_discordsh_listings_featured
    ON discordsh.listings (kind, featured_until DESC)
    WHERE status = 1 AND featured_until IS NOT NULL;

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

DROP TRIGGER trg_discordsh_listings_updated_at ON discordsh.listings;
CREATE TRIGGER trg_discordsh_listings_updated_at
    BEFORE UPDATE ON discordsh.listings
    FOR EACH ROW
    WHEN ((OLD.slug, OLD.name, OLD.summary, OLD.description, OLD.icon_url,
           OLD.banner_url, OLD.categories, OLD.tags, OLD.language)
          IS DISTINCT FROM
          (NEW.slug, NEW.name, NEW.summary, NEW.description, NEW.icon_url,
           NEW.banner_url, NEW.categories, NEW.tags, NEW.language))
    EXECUTE FUNCTION discordsh.trg_servers_updated_at();

GRANT SELECT (language, featured_until) ON discordsh.listings TO anon, authenticated;

-- ===========================================
-- SERVERS — what the bot reads back from Discord
-- ===========================================

ALTER TABLE discordsh.servers
    ADD COLUMN presence_count  BIGINT NOT NULL DEFAULT 0 CHECK (presence_count >= 0),
    ADD COLUMN refreshed_at    TIMESTAMPTZ,
    ADD COLUMN invite_failures SMALLINT NOT NULL DEFAULT 0 CHECK (invite_failures >= 0);

COMMENT ON COLUMN discordsh.servers.invite_failures IS
    'Dead invite reads in a row. At 3 the listing leaves every list until the invite changes.';

CREATE INDEX idx_discordsh_servers_refresh
    ON discordsh.servers (refreshed_at ASC NULLS FIRST);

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

-- A new invite is a new chance: it is read again on the next pass rather
-- than inheriting the dead one's count.
CREATE FUNCTION discordsh.trg_servers_invite_changed()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    NEW.invite_failures := 0;
    NEW.refreshed_at    := NULL;
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.trg_servers_invite_changed() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.trg_servers_invite_changed() TO service_role;
ALTER FUNCTION discordsh.trg_servers_invite_changed() OWNER TO service_role;

CREATE TRIGGER trg_discordsh_servers_invite_changed
    BEFORE UPDATE OF invite_code ON discordsh.servers
    FOR EACH ROW
    WHEN (OLD.invite_code IS DISTINCT FROM NEW.invite_code)
    EXECUTE FUNCTION discordsh.trg_servers_invite_changed();

GRANT SELECT (presence_count, refreshed_at) ON discordsh.servers TO anon, authenticated;

-- ===========================================
-- STAFF
-- ===========================================

-- MODERATOR or CONTENT_MODERATE, or superadmin: the test forum.has_staff_permission makes.
CREATE FUNCTION discordsh.is_moderator(p_user_id UUID)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT p_user_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM staff.members m
         WHERE m.user_id = p_user_id
           AND (m.permissions & (x'00001002'::int | x'40000000'::int)) <> 0
    )
$$;

REVOKE ALL ON FUNCTION discordsh.is_moderator(UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.is_moderator(UUID) TO service_role;
ALTER FUNCTION discordsh.is_moderator(UUID) OWNER TO service_role;

CREATE TABLE discordsh.moderation_log (
    log_id      TEXT PRIMARY KEY DEFAULT public.gen_ulid(),
    listing_id  TEXT REFERENCES discordsh.listings (listing_id) ON DELETE SET NULL,
    actor_id    UUID REFERENCES auth.users (id) ON DELETE SET NULL,
    action      TEXT NOT NULL
                CONSTRAINT moderation_log_action_valid
                CHECK (action IN ('status', 'feature', 'review', 'report')),
    detail      JSONB NOT NULL DEFAULT '{}',
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

COMMENT ON TABLE discordsh.moderation_log IS
    'Every staff action on a listing, a review or a report';

CREATE INDEX idx_discordsh_moderation_log_listing
    ON discordsh.moderation_log (listing_id, created_at DESC);

-- ===========================================
-- STATS — per listing per UTC day
-- ===========================================

CREATE TABLE discordsh.listing_stats_daily (
    listing_id  TEXT NOT NULL REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    day         DATE NOT NULL,
    views       BIGINT NOT NULL DEFAULT 0 CHECK (views >= 0),
    joins       BIGINT NOT NULL DEFAULT 0 CHECK (joins >= 0),
    votes       BIGINT NOT NULL DEFAULT 0 CHECK (votes >= 0),
    bumps       BIGINT NOT NULL DEFAULT 0 CHECK (bumps >= 0),
    PRIMARY KEY (listing_id, day)
);

COMMENT ON TABLE discordsh.listing_stats_daily IS
    'Page views, join clicks, votes and bumps per listing per UTC day';

CREATE FUNCTION discordsh.count_stat(p_listing_id TEXT, p_event TEXT, p_at TIMESTAMPTZ DEFAULT NOW())
RETURNS VOID
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    INSERT INTO discordsh.listing_stats_daily AS s (listing_id, day, views, joins, votes, bumps)
    VALUES (p_listing_id, (p_at AT TIME ZONE 'UTC')::date,
            (p_event = 'view')::int, (p_event = 'join')::int,
            (p_event = 'vote')::int, (p_event = 'bump')::int)
    ON CONFLICT (listing_id, day) DO UPDATE
       SET views = s.views + EXCLUDED.views,
           joins = s.joins + EXCLUDED.joins,
           votes = s.votes + EXCLUDED.votes,
           bumps = s.bumps + EXCLUDED.bumps
$$;

REVOKE ALL ON FUNCTION discordsh.count_stat(TEXT, TEXT, TIMESTAMPTZ) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.count_stat(TEXT, TEXT, TIMESTAMPTZ) TO service_role;
ALTER FUNCTION discordsh.count_stat(TEXT, TEXT, TIMESTAMPTZ) OWNER TO service_role;

-- Apart from trg_votes_counter so a vote's counters and its day can be
-- reasoned about one at a time; a deleted vote leaves its day alone, as
-- the day it was cast is still the day it was cast.
CREATE FUNCTION discordsh.trg_votes_daily()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    PERFORM discordsh.count_stat(NEW.listing_id, 'vote', NEW.created_at);
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.trg_votes_daily() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.trg_votes_daily() TO service_role;
ALTER FUNCTION discordsh.trg_votes_daily() OWNER TO service_role;

CREATE TRIGGER trg_discordsh_votes_daily
    AFTER INSERT ON discordsh.votes
    FOR EACH ROW EXECUTE FUNCTION discordsh.trg_votes_daily();

INSERT INTO discordsh.listing_stats_daily (listing_id, day, votes)
SELECT listing_id, (created_at AT TIME ZONE 'UTC')::date, count(*)
  FROM discordsh.votes
 GROUP BY 1, 2;

-- Views and joins are counted for live listings only; the caller dedups.
CREATE FUNCTION discordsh.service_record_event(p_listing_id TEXT, p_event TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF p_event NOT IN ('view', 'join') THEN RETURN false; END IF;
    IF NOT EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.status = 1
    ) THEN
        RETURN false;
    END IF;
    PERFORM discordsh.count_stat(p_listing_id, p_event);
    RETURN true;
END;
$$;

COMMENT ON FUNCTION discordsh.service_record_event(TEXT, TEXT) IS
    'Internal: count a page view or a join click for a live listing. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_record_event(TEXT, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_record_event(TEXT, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_record_event(TEXT, TEXT) OWNER TO service_role;

CREATE FUNCTION discordsh.service_listing_stats(
    p_user_id    UUID,
    p_listing_id TEXT,
    p_days       INTEGER DEFAULT 30
)
RETURNS TABLE(day DATE, views BIGINT, joins BIGINT, votes BIGINT, bumps BIGINT)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.owner_id = p_user_id
    ) AND NOT discordsh.is_moderator(p_user_id) THEN
        RETURN;
    END IF;

    p_days := LEAST(GREATEST(coalesce(p_days, 30), 1), 365);

    RETURN QUERY
    SELECT s.day, s.views, s.joins, s.votes, s.bumps
      FROM discordsh.listing_stats_daily s
     WHERE s.listing_id = p_listing_id
       AND s.day > (NOW() AT TIME ZONE 'UTC')::date - p_days
     ORDER BY s.day;
END;
$$;

COMMENT ON FUNCTION discordsh.service_listing_stats(UUID, TEXT, INTEGER) IS
    'Internal: daily stats for a listing, for its owner or staff; no rows for anyone else.';

REVOKE ALL ON FUNCTION discordsh.service_listing_stats(UUID, TEXT, INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_listing_stats(UUID, TEXT, INTEGER) TO service_role;
ALTER FUNCTION discordsh.service_listing_stats(UUID, TEXT, INTEGER) OWNER TO service_role;

-- ===========================================
-- BUMPS
-- ===========================================

CREATE TABLE discordsh.bumps (
    bump_id     TEXT PRIMARY KEY DEFAULT public.gen_ulid(),
    listing_id  TEXT NOT NULL REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    user_id     UUID NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

COMMENT ON TABLE discordsh.bumps IS
    'Every bump. 2h per listing and 10 per bumper per 24h, enforced by service_bump_listing.';

CREATE INDEX idx_discordsh_bumps_user
    ON discordsh.bumps (user_id, created_at DESC);
CREATE INDEX idx_discordsh_bumps_listing
    ON discordsh.bumps (listing_id, created_at DESC);

CREATE FUNCTION discordsh.service_bump_listing(p_listing_id TEXT, p_user_id UUID)
RETURNS TABLE(success BOOLEAN, bumped_at TIMESTAMPTZ, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_bumped_at TIMESTAMPTZ;
    v_count     INTEGER;
BEGIN
    IF p_user_id IS NULL THEN
        RETURN QUERY SELECT false, NULL::TIMESTAMPTZ, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(
        hashtextextended('discordsh:bump-user:' || p_user_id::text, 0)
    );

    SELECT l.bumped_at INTO v_bumped_at
      FROM discordsh.listings l
     WHERE l.listing_id = p_listing_id AND l.status = 1
       FOR UPDATE;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, NULL::TIMESTAMPTZ, 'Listing not found or not active.'::TEXT;
        RETURN;
    END IF;

    IF v_bumped_at IS NOT NULL AND v_bumped_at > NOW() - INTERVAL '2 hours' THEN
        RETURN QUERY SELECT false, v_bumped_at,
            ('Bumped recently. Bump again after ' ||
             to_char((v_bumped_at + INTERVAL '2 hours') AT TIME ZONE 'UTC', 'HH24:MI "UTC"'))::TEXT;
        RETURN;
    END IF;

    SELECT count(*) INTO v_count
      FROM discordsh.bumps b
     WHERE b.user_id = p_user_id AND b.created_at > NOW() - INTERVAL '24 hours';

    IF v_count >= 10 THEN
        RETURN QUERY SELECT false, v_bumped_at,
            'Daily bump limit reached (10 per 24 hours). Try again later.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.listings l SET bumped_at = NOW() WHERE l.listing_id = p_listing_id;
    INSERT INTO discordsh.bumps (listing_id, user_id) VALUES (p_listing_id, p_user_id);
    PERFORM discordsh.count_stat(p_listing_id, 'bump');

    RETURN QUERY SELECT true, NOW(), 'Bumped.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_bump_listing(TEXT, UUID) IS
    'Internal: bump a live listing to the top of the bumped sort. 2h per listing, 10 per bumper per 24h. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_bump_listing(TEXT, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_bump_listing(TEXT, UUID) TO service_role;
ALTER FUNCTION discordsh.service_bump_listing(TEXT, UUID) OWNER TO service_role;

-- ===========================================
-- FAVORITES
-- ===========================================

CREATE TABLE discordsh.favorites (
    user_id     UUID NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    listing_id  TEXT NOT NULL REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (user_id, listing_id)
);

COMMENT ON TABLE discordsh.favorites IS
    'Listings a user has saved. 500 per user, enforced by service_set_favorite.';

CREATE INDEX idx_discordsh_favorites_listing
    ON discordsh.favorites (listing_id);
CREATE INDEX idx_discordsh_favorites_user_recent
    ON discordsh.favorites (user_id, created_at DESC);

CREATE FUNCTION discordsh.service_set_favorite(p_user_id UUID, p_listing_id TEXT, p_on BOOLEAN)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF p_user_id IS NULL THEN
        RETURN QUERY SELECT false, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    IF NOT coalesce(p_on, false) THEN
        DELETE FROM discordsh.favorites f
         WHERE f.user_id = p_user_id AND f.listing_id = p_listing_id;
        RETURN QUERY SELECT true, 'Removed from favorites.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(
        hashtextextended('discordsh:favorite-user:' || p_user_id::text, 0)
    );

    IF NOT EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.status = 1
    ) THEN
        RETURN QUERY SELECT false, 'Listing not found or not active.'::TEXT;
        RETURN;
    END IF;

    IF (SELECT count(*) FROM discordsh.favorites f WHERE f.user_id = p_user_id) >= 500 THEN
        RETURN QUERY SELECT false, 'Favorites are full (500). Remove one first.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.favorites (user_id, listing_id)
    VALUES (p_user_id, p_listing_id)
    ON CONFLICT DO NOTHING;

    RETURN QUERY SELECT true, 'Added to favorites.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_set_favorite(UUID, TEXT, BOOLEAN) IS
    'Internal: add or remove a favorite. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_set_favorite(UUID, TEXT, BOOLEAN) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_set_favorite(UUID, TEXT, BOOLEAN) TO service_role;
ALTER FUNCTION discordsh.service_set_favorite(UUID, TEXT, BOOLEAN) OWNER TO service_role;

-- ===========================================
-- REVIEWS
-- ===========================================

CREATE TABLE discordsh.reviews (
    review_id   TEXT NOT NULL UNIQUE DEFAULT public.gen_ulid(),
    listing_id  TEXT NOT NULL REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    user_id     UUID NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    rating      SMALLINT NOT NULL CHECK (rating BETWEEN 1 AND 5),
    body        TEXT
                CHECK (body IS NULL OR (char_length(body) BETWEEN 1 AND 1000 AND discordsh.is_safe_text(body))),
    reply       TEXT
                CHECK (reply IS NULL OR (char_length(reply) BETWEEN 1 AND 1000 AND discordsh.is_safe_text(reply))),
    -- 1 shown, 3 hidden by staff.
    status      SMALLINT NOT NULL DEFAULT 1 CHECK (status IN (1, 3)),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ,
    reply_at    TIMESTAMPTZ,
    PRIMARY KEY (listing_id, user_id)
);

COMMENT ON TABLE discordsh.reviews IS
    'One review per voter per listing, with one reply from its owner. review_id is the handle a page sees; user_id never leaves the service.';

CREATE INDEX idx_discordsh_reviews_listing
    ON discordsh.reviews (listing_id, created_at DESC)
    WHERE status = 1;
CREATE INDEX idx_discordsh_reviews_user
    ON discordsh.reviews (user_id);

CREATE FUNCTION discordsh.service_put_review(
    p_user_id    UUID,
    p_listing_id TEXT,
    p_rating     SMALLINT,
    p_body       TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, review_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_owner UUID;
    v_id    TEXT;
BEGIN
    SELECT l.owner_id INTO v_owner
      FROM discordsh.listings l
     WHERE l.listing_id = p_listing_id AND l.status = 1;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Listing not found or not active.'::TEXT;
        RETURN;
    END IF;
    IF v_owner = p_user_id THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'You cannot review your own listing.'::TEXT;
        RETURN;
    END IF;
    -- A review costs a vote first, which costs a signed-in account and
    -- spends one of its 50 a day.
    IF NOT EXISTS (
        SELECT 1 FROM discordsh.votes v
         WHERE v.listing_id = p_listing_id AND v.user_id = p_user_id
    ) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Vote for this listing before reviewing it.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.reviews AS r (listing_id, user_id, rating, body)
    VALUES (p_listing_id, p_user_id, p_rating, nullif(btrim(p_body), ''))
    ON CONFLICT (listing_id, user_id) DO UPDATE
       SET rating     = EXCLUDED.rating,
           body       = EXCLUDED.body,
           updated_at = NOW()
    RETURNING r.review_id INTO v_id;

    RETURN QUERY SELECT true, v_id, 'Review saved.'::TEXT;

EXCEPTION
    WHEN check_violation OR not_null_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT, ('Validation failed: ' || SQLERRM)::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_put_review(UUID, TEXT, SMALLINT, TEXT) IS
    'Internal: write or rewrite the caller''s review of a live listing they have voted for. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_put_review(UUID, TEXT, SMALLINT, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_put_review(UUID, TEXT, SMALLINT, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_put_review(UUID, TEXT, SMALLINT, TEXT) OWNER TO service_role;

CREATE FUNCTION discordsh.service_delete_review(p_user_id UUID, p_listing_id TEXT)
RETURNS BOOLEAN
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    WITH gone AS (
        DELETE FROM discordsh.reviews r
         WHERE r.listing_id = p_listing_id AND r.user_id = p_user_id
        RETURNING 1
    )
    SELECT EXISTS (SELECT 1 FROM gone)
$$;

REVOKE ALL ON FUNCTION discordsh.service_delete_review(UUID, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_delete_review(UUID, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_delete_review(UUID, TEXT) OWNER TO service_role;

CREATE FUNCTION discordsh.service_reply_review(p_owner_id UUID, p_review_id TEXT, p_reply TEXT)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    UPDATE discordsh.reviews r
       SET reply    = nullif(btrim(p_reply), ''),
           reply_at = CASE WHEN nullif(btrim(p_reply), '') IS NULL THEN NULL ELSE NOW() END
      FROM discordsh.listings l
     WHERE r.review_id = p_review_id
       AND l.listing_id = r.listing_id
       AND l.owner_id = p_owner_id;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 'Review not found.'::TEXT;
        RETURN;
    END IF;
    RETURN QUERY SELECT true, 'Reply saved.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, ('Validation failed: ' || SQLERRM)::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_reply_review(UUID, TEXT, TEXT) IS
    'Internal: the listing owner sets or clears their reply to a review. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_reply_review(UUID, TEXT, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_reply_review(UUID, TEXT, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_reply_review(UUID, TEXT, TEXT) OWNER TO service_role;

CREATE FUNCTION discordsh.service_list_reviews(
    p_listing_id TEXT,
    p_limit      INTEGER DEFAULT 20,
    p_page       INTEGER DEFAULT 1
)
RETURNS TABLE(
    review_id   TEXT,
    username    TEXT,
    rating      SMALLINT,
    body        TEXT,
    reply       TEXT,
    created_at  TIMESTAMPTZ,
    updated_at  TIMESTAMPTZ,
    reply_at    TIMESTAMPTZ,
    total_count BIGINT
)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    p_limit := LEAST(GREATEST(coalesce(p_limit, 20), 1), 50);
    p_page  := LEAST(GREATEST(coalesce(p_page, 1), 1), 1000);

    RETURN QUERY
    SELECT r.review_id, u.username::TEXT, r.rating, r.body, r.reply,
           r.created_at, r.updated_at, r.reply_at,
           count(*) OVER ()
      FROM discordsh.reviews r
      LEFT JOIN profile.username u ON u.user_id = r.user_id
     WHERE r.listing_id = p_listing_id AND r.status = 1
     ORDER BY r.created_at DESC, r.review_id DESC
     LIMIT p_limit
    OFFSET (p_page - 1) * p_limit;
END;
$$;

COMMENT ON FUNCTION discordsh.service_list_reviews(TEXT, INTEGER, INTEGER) IS
    'Internal: shown reviews of a listing, newest first, with each reviewer''s username. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_list_reviews(TEXT, INTEGER, INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_list_reviews(TEXT, INTEGER, INTEGER) TO service_role;
-- profile.username is not granted to service_role; the mail RPCs read it
-- the same way, as postgres.
ALTER FUNCTION discordsh.service_list_reviews(TEXT, INTEGER, INTEGER) OWNER TO postgres;

-- ===========================================
-- REPORTS
-- ===========================================

CREATE TABLE discordsh.reports (
    report_id   TEXT PRIMARY KEY DEFAULT public.gen_ulid(),
    listing_id  TEXT NOT NULL REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    reporter_id UUID REFERENCES auth.users (id) ON DELETE SET NULL,
    -- 1 spam or fake, 2 adult content not marked nsfw, 3 harassment or hate,
    -- 4 scam or phishing, 5 dead invite, 6 other
    reason      SMALLINT NOT NULL CHECK (reason BETWEEN 1 AND 6),
    detail      TEXT
                CHECK (detail IS NULL OR (char_length(detail) BETWEEN 1 AND 500 AND discordsh.is_safe_text(detail))),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    resolved_at TIMESTAMPTZ,
    resolved_by UUID REFERENCES auth.users (id) ON DELETE SET NULL,
    -- 1 actioned, 2 dismissed
    resolution  SMALLINT CHECK (resolution IS NULL OR resolution IN (1, 2)),
    CONSTRAINT reports_resolved_together
        CHECK ((resolved_at IS NULL) = (resolution IS NULL))
);

COMMENT ON TABLE discordsh.reports IS
    'Reports against listings. One open report per reporter per listing; 10 open per reporter.';

CREATE UNIQUE INDEX idx_discordsh_reports_open_once
    ON discordsh.reports (listing_id, reporter_id)
    WHERE resolved_at IS NULL;
CREATE INDEX idx_discordsh_reports_queue
    ON discordsh.reports (created_at)
    WHERE resolved_at IS NULL;
CREATE INDEX idx_discordsh_reports_reporter
    ON discordsh.reports (reporter_id)
    WHERE resolved_at IS NULL;

CREATE FUNCTION discordsh.service_report_listing(
    p_user_id    UUID,
    p_listing_id TEXT,
    p_reason     SMALLINT,
    p_detail     TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF p_user_id IS NULL THEN
        RETURN QUERY SELECT false, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(
        hashtextextended('discordsh:report-user:' || p_user_id::text, 0)
    );

    IF NOT EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.status IN (1, 2)
    ) THEN
        RETURN QUERY SELECT false, 'Listing not found.'::TEXT;
        RETURN;
    END IF;

    IF (SELECT count(*) FROM discordsh.reports r
         WHERE r.reporter_id = p_user_id AND r.resolved_at IS NULL) >= 10 THEN
        RETURN QUERY SELECT false,
            'You have 10 reports waiting on review. Try again once they are worked.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.reports (listing_id, reporter_id, reason, detail)
    VALUES (p_listing_id, p_user_id, p_reason, nullif(btrim(p_detail), ''));

    RETURN QUERY SELECT true, 'Report sent. Thank you.'::TEXT;

EXCEPTION
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, 'You already reported this listing.'::TEXT;
    WHEN check_violation OR not_null_violation THEN
        RETURN QUERY SELECT false, ('Validation failed: ' || SQLERRM)::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_report_listing(UUID, TEXT, SMALLINT, TEXT) IS
    'Internal: report a listing to staff. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_report_listing(UUID, TEXT, SMALLINT, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_report_listing(UUID, TEXT, SMALLINT, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_report_listing(UUID, TEXT, SMALLINT, TEXT) OWNER TO service_role;

-- ===========================================
-- STAFF FUNCTIONS — each refuses anyone is_moderator does not pass
-- ===========================================

CREATE FUNCTION discordsh.service_staff_queue(p_staff_id UUID, p_limit INTEGER DEFAULT 50)
RETURNS TABLE(
    listing_id   TEXT,
    kind         TEXT,
    slug         TEXT,
    name         TEXT,
    summary      TEXT,
    icon_url     TEXT,
    status       SMALLINT,
    verified_at  TIMESTAMPTZ,
    created_at   TIMESTAMPTZ,
    open_reports BIGINT,
    reasons      SMALLINT[],
    details      TEXT[],
    first_report TIMESTAMPTZ
)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN RETURN; END IF;
    p_limit := LEAST(GREATEST(coalesce(p_limit, 50), 1), 200);

    -- Reported listings first, oldest report first; then bots waiting on
    -- approval, which only staff can make live.
    RETURN QUERY
    SELECT l.listing_id, l.kind, l.slug, l.name, l.summary, l.icon_url,
           l.status, l.verified_at, l.created_at,
           count(r.report_id),
           coalesce(array_agg(DISTINCT r.reason) FILTER (WHERE r.report_id IS NOT NULL), '{}'),
           coalesce(array_agg(r.detail ORDER BY r.created_at) FILTER (WHERE r.detail IS NOT NULL), '{}'),
           min(r.created_at)
      FROM discordsh.listings l
      LEFT JOIN discordsh.reports r
             ON r.listing_id = l.listing_id AND r.resolved_at IS NULL
     WHERE r.report_id IS NOT NULL
        OR (l.kind = 'bot' AND l.status = 2)
     GROUP BY l.listing_id
     ORDER BY count(r.report_id) = 0, min(r.created_at), l.created_at
     LIMIT p_limit;
END;
$$;

COMMENT ON FUNCTION discordsh.service_staff_queue(UUID, INTEGER) IS
    'Internal: listings with open reports, then bots waiting on approval. Staff only.';

REVOKE ALL ON FUNCTION discordsh.service_staff_queue(UUID, INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_staff_queue(UUID, INTEGER) TO service_role;
ALTER FUNCTION discordsh.service_staff_queue(UUID, INTEGER) OWNER TO service_role;

CREATE FUNCTION discordsh.service_staff_set_status(
    p_staff_id   UUID,
    p_listing_id TEXT,
    p_status     SMALLINT,
    p_note       TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_old SMALLINT;
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN
        RETURN QUERY SELECT false, 'Staff only.'::TEXT;
        RETURN;
    END IF;
    IF p_status NOT IN (1, 2, 3, 4) THEN
        RETURN QUERY SELECT false, 'Unknown status.'::TEXT;
        RETURN;
    END IF;

    SELECT l.status INTO v_old
      FROM discordsh.listings l
     WHERE l.listing_id = p_listing_id
       FOR UPDATE;
    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 'Listing not found.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.listings l SET status = p_status WHERE l.listing_id = p_listing_id;

    -- Hiding or banning is the action the reports asked for; making a
    -- listing live dismisses them.
    UPDATE discordsh.reports r
       SET resolved_at = NOW(),
           resolved_by = p_staff_id,
           resolution  = CASE WHEN p_status IN (3, 4) THEN 1 ELSE 2 END
     WHERE r.listing_id = p_listing_id AND r.resolved_at IS NULL;

    INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
    VALUES (p_listing_id, p_staff_id, 'status',
            jsonb_build_object('from', v_old, 'to', p_status, 'note', p_note));

    RETURN QUERY SELECT true, 'Status set.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_staff_set_status(UUID, TEXT, SMALLINT, TEXT) IS
    'Internal: staff set a listing live, pending, hidden or banned, resolving its open reports. Logged.';

REVOKE ALL ON FUNCTION discordsh.service_staff_set_status(UUID, TEXT, SMALLINT, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_staff_set_status(UUID, TEXT, SMALLINT, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_staff_set_status(UUID, TEXT, SMALLINT, TEXT) OWNER TO service_role;

CREATE FUNCTION discordsh.service_staff_dismiss_reports(p_staff_id UUID, p_listing_id TEXT)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_count INTEGER;
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN
        RETURN QUERY SELECT false, 'Staff only.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.reports r
       SET resolved_at = NOW(), resolved_by = p_staff_id, resolution = 2
     WHERE r.listing_id = p_listing_id AND r.resolved_at IS NULL;
    GET DIAGNOSTICS v_count = ROW_COUNT;

    INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
    VALUES (p_listing_id, p_staff_id, 'report',
            jsonb_build_object('dismissed', v_count));

    RETURN QUERY SELECT true, (v_count || ' report(s) dismissed.')::TEXT;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_staff_dismiss_reports(UUID, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_staff_dismiss_reports(UUID, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_staff_dismiss_reports(UUID, TEXT) OWNER TO service_role;

CREATE FUNCTION discordsh.service_staff_feature(
    p_staff_id   UUID,
    p_listing_id TEXT,
    p_until      TIMESTAMPTZ
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN
        RETURN QUERY SELECT false, 'Staff only.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.listings l SET featured_until = p_until WHERE l.listing_id = p_listing_id;
    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 'Listing not found.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
    VALUES (p_listing_id, p_staff_id, 'feature', jsonb_build_object('until', p_until));

    RETURN QUERY SELECT true,
        CASE WHEN p_until IS NULL OR p_until <= NOW() THEN 'No longer featured.' ELSE 'Featured.' END::TEXT;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_staff_feature(UUID, TEXT, TIMESTAMPTZ) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_staff_feature(UUID, TEXT, TIMESTAMPTZ) TO service_role;
ALTER FUNCTION discordsh.service_staff_feature(UUID, TEXT, TIMESTAMPTZ) OWNER TO service_role;

CREATE FUNCTION discordsh.service_staff_set_review_status(
    p_staff_id  UUID,
    p_review_id TEXT,
    p_status    SMALLINT
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_listing TEXT;
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN
        RETURN QUERY SELECT false, 'Staff only.'::TEXT;
        RETURN;
    END IF;
    IF p_status NOT IN (1, 3) THEN
        RETURN QUERY SELECT false, 'Unknown status.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.reviews r SET status = p_status
     WHERE r.review_id = p_review_id
    RETURNING r.listing_id INTO v_listing;
    IF v_listing IS NULL THEN
        RETURN QUERY SELECT false, 'Review not found.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
    VALUES (v_listing, p_staff_id, 'review',
            jsonb_build_object('review_id', p_review_id, 'status', p_status));

    RETURN QUERY SELECT true, 'Review status set.'::TEXT;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_staff_set_review_status(UUID, TEXT, SMALLINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_staff_set_review_status(UUID, TEXT, SMALLINT) TO service_role;
ALTER FUNCTION discordsh.service_staff_set_review_status(UUID, TEXT, SMALLINT) OWNER TO service_role;

-- ===========================================
-- HOOKS — vote webhooks and a listing's secret
-- ===========================================

CREATE TABLE discordsh.listing_hooks (
    listing_id  TEXT PRIMARY KEY REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    -- Which hosts a hook may name is the sender's rule, not the table's,
    -- so it can widen without a migration.
    webhook_url TEXT
                CHECK (webhook_url IS NULL OR (webhook_url ~ '^https://' AND discordsh.is_safe_url(webhook_url))),
    secret      TEXT NOT NULL
                DEFAULT replace(gen_random_uuid()::text, '-', '') || replace(gen_random_uuid()::text, '-', ''),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ,
    last_status SMALLINT,
    last_at     TIMESTAMPTZ,
    -- Delivery stops at 50 failures in a row; saving the hook again resets it.
    failures    INTEGER NOT NULL DEFAULT 0 CHECK (failures >= 0)
);

COMMENT ON TABLE discordsh.listing_hooks IS
    'A listing''s vote webhook and its secret, which also keys a bot''s stats posts. Service role only.';

CREATE FUNCTION discordsh.service_get_hook(p_owner_id UUID, p_listing_id TEXT)
RETURNS TABLE(
    webhook_url TEXT,
    secret      TEXT,
    last_status SMALLINT,
    last_at     TIMESTAMPTZ,
    failures    INTEGER
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.owner_id = p_owner_id
    ) THEN
        RETURN;
    END IF;

    -- The secret exists from the first look, so a bot owner has a key
    -- before they have a webhook.
    INSERT INTO discordsh.listing_hooks (listing_id) VALUES (p_listing_id)
    ON CONFLICT (listing_id) DO NOTHING;

    RETURN QUERY
    SELECT h.webhook_url, h.secret, h.last_status, h.last_at, h.failures
      FROM discordsh.listing_hooks h
     WHERE h.listing_id = p_listing_id;
END;
$$;

COMMENT ON FUNCTION discordsh.service_get_hook(UUID, TEXT) IS
    'Internal: the owner''s view of their listing''s webhook and secret; the secret is made on first read.';

REVOKE ALL ON FUNCTION discordsh.service_get_hook(UUID, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_get_hook(UUID, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_get_hook(UUID, TEXT) OWNER TO service_role;

CREATE FUNCTION discordsh.service_set_hook(
    p_owner_id    UUID,
    p_listing_id  TEXT,
    p_webhook_url TEXT,
    p_rotate      BOOLEAN DEFAULT false
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.owner_id = p_owner_id
    ) THEN
        RETURN QUERY SELECT false, 'Listing not found.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.listing_hooks AS h (listing_id, webhook_url)
    VALUES (p_listing_id, nullif(btrim(p_webhook_url), ''))
    ON CONFLICT (listing_id) DO UPDATE
       SET webhook_url = EXCLUDED.webhook_url,
           secret      = CASE WHEN coalesce(p_rotate, false) THEN EXCLUDED.secret ELSE h.secret END,
           updated_at  = NOW(),
           failures    = 0;

    RETURN QUERY SELECT true, 'Webhook saved.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, 'The webhook must be an https:// URL.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_set_hook(UUID, TEXT, TEXT, BOOLEAN) IS
    'Internal: the owner sets or clears their listing''s webhook, optionally rotating its secret.';

REVOKE ALL ON FUNCTION discordsh.service_set_hook(UUID, TEXT, TEXT, BOOLEAN) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_set_hook(UUID, TEXT, TEXT, BOOLEAN) TO service_role;
ALTER FUNCTION discordsh.service_set_hook(UUID, TEXT, TEXT, BOOLEAN) OWNER TO service_role;

-- What the sender needs once a vote has counted. No row: nothing to send.
CREATE FUNCTION discordsh.service_vote_hook(p_listing_id TEXT, p_user_id UUID)
RETURNS TABLE(
    webhook_url TEXT,
    secret      TEXT,
    kind        TEXT,
    name        TEXT,
    voter_id    TEXT,
    month_votes BIGINT
)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT h.webhook_url, h.secret, l.kind, l.name,
           profile.service_get_discord_provider_id(p_user_id),
           coalesce(m.votes, 0)
      FROM discordsh.listing_hooks h
      JOIN discordsh.listings l ON l.listing_id = h.listing_id
      LEFT JOIN discordsh.listing_vote_months m
             ON m.listing_id = l.listing_id
            AND m.month = date_trunc('month', NOW() AT TIME ZONE 'UTC')::date
     WHERE h.listing_id = p_listing_id
       AND h.webhook_url IS NOT NULL
       AND h.failures < 50
$$;

REVOKE ALL ON FUNCTION discordsh.service_vote_hook(TEXT, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_vote_hook(TEXT, UUID) TO service_role;
ALTER FUNCTION discordsh.service_vote_hook(TEXT, UUID) OWNER TO service_role;

CREATE FUNCTION discordsh.service_hook_result(p_listing_id TEXT, p_status SMALLINT)
RETURNS VOID
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    UPDATE discordsh.listing_hooks h
       SET last_status = p_status,
           last_at     = NOW(),
           failures    = CASE WHEN p_status BETWEEN 200 AND 299 THEN 0 ELSE h.failures + 1 END
     WHERE h.listing_id = p_listing_id
$$;

REVOKE ALL ON FUNCTION discordsh.service_hook_result(TEXT, SMALLINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_hook_result(TEXT, SMALLINT) TO service_role;
ALTER FUNCTION discordsh.service_hook_result(TEXT, SMALLINT) OWNER TO service_role;

-- ===========================================
-- REMINDERS
-- ===========================================

CREATE TABLE discordsh.vote_reminders (
    user_id     UUID NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    listing_id  TEXT NOT NULL REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    -- The vote whose cooldown was last reminded of; one reminder per vote.
    sent_for    TIMESTAMPTZ,
    PRIMARY KEY (user_id, listing_id)
);

COMMENT ON TABLE discordsh.vote_reminders IS
    'Opt-in reminders that a listing can be voted for again. 100 per user.';

CREATE INDEX idx_discordsh_vote_reminders_listing
    ON discordsh.vote_reminders (listing_id);

CREATE FUNCTION discordsh.service_set_reminder(p_user_id UUID, p_listing_id TEXT, p_on BOOLEAN)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF p_user_id IS NULL THEN
        RETURN QUERY SELECT false, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    IF NOT coalesce(p_on, false) THEN
        DELETE FROM discordsh.vote_reminders r
         WHERE r.user_id = p_user_id AND r.listing_id = p_listing_id;
        RETURN QUERY SELECT true, 'Reminder off.'::TEXT;
        RETURN;
    END IF;

    IF profile.service_get_discord_provider_id(p_user_id) IS NULL THEN
        RETURN QUERY SELECT false, 'Reminders come by Discord DM. Sign in with Discord first.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(
        hashtextextended('discordsh:reminder-user:' || p_user_id::text, 0)
    );

    IF NOT EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.status = 1
    ) THEN
        RETURN QUERY SELECT false, 'Listing not found or not active.'::TEXT;
        RETURN;
    END IF;

    IF (SELECT count(*) FROM discordsh.vote_reminders r WHERE r.user_id = p_user_id) >= 100 THEN
        RETURN QUERY SELECT false, 'Reminders are full (100). Turn one off first.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.vote_reminders (user_id, listing_id)
    VALUES (p_user_id, p_listing_id)
    ON CONFLICT DO NOTHING;

    RETURN QUERY SELECT true, 'Reminder on.'::TEXT;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_set_reminder(UUID, TEXT, BOOLEAN) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_set_reminder(UUID, TEXT, BOOLEAN) TO service_role;
ALTER FUNCTION discordsh.service_set_reminder(UUID, TEXT, BOOLEAN) OWNER TO service_role;

CREATE FUNCTION discordsh.service_due_reminders(p_limit INTEGER DEFAULT 50)
RETURNS TABLE(
    user_id    UUID,
    discord_id TEXT,
    listing_id TEXT,
    slug       TEXT,
    name       TEXT,
    vote_at    TIMESTAMPTZ
)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT r.user_id, profile.service_get_discord_provider_id(r.user_id),
           r.listing_id, l.slug, l.name, v.vote_at
      FROM discordsh.vote_reminders r
      JOIN discordsh.listings l ON l.listing_id = r.listing_id AND l.status = 1
      CROSS JOIN LATERAL (
          SELECT max(x.created_at) AS vote_at
            FROM discordsh.votes x
           WHERE x.listing_id = r.listing_id AND x.user_id = r.user_id
      ) v
     WHERE v.vote_at IS NOT NULL
       AND v.vote_at <= NOW() - INTERVAL '12 hours'
       AND v.vote_at >  NOW() - INTERVAL '7 days'
       AND (r.sent_for IS NULL OR r.sent_for < v.vote_at)
     ORDER BY v.vote_at
     LIMIT LEAST(GREATEST(coalesce(p_limit, 50), 1), 500)
$$;

COMMENT ON FUNCTION discordsh.service_due_reminders(INTEGER) IS
    'Internal: reminders whose vote cooldown has ended, oldest first. The sender marks each with service_mark_reminded.';

REVOKE ALL ON FUNCTION discordsh.service_due_reminders(INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_due_reminders(INTEGER) TO service_role;
ALTER FUNCTION discordsh.service_due_reminders(INTEGER) OWNER TO service_role;

CREATE FUNCTION discordsh.service_mark_reminded(p_user_id UUID, p_listing_id TEXT, p_vote_at TIMESTAMPTZ)
RETURNS VOID
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    UPDATE discordsh.vote_reminders r
       SET sent_for = p_vote_at
     WHERE r.user_id = p_user_id AND r.listing_id = p_listing_id
$$;

REVOKE ALL ON FUNCTION discordsh.service_mark_reminded(UUID, TEXT, TIMESTAMPTZ) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_mark_reminded(UUID, TEXT, TIMESTAMPTZ) TO service_role;
ALTER FUNCTION discordsh.service_mark_reminded(UUID, TEXT, TIMESTAMPTZ) OWNER TO service_role;

-- ===========================================
-- REFRESH — the bot re-reads each guild through its invite
-- ===========================================

CREATE FUNCTION discordsh.service_stale_servers(p_limit INTEGER DEFAULT 20)
RETURNS TABLE(server_id TEXT, invite_code TEXT)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT s.server_id, s.invite_code
      FROM discordsh.servers s
      JOIN discordsh.listings l ON l.listing_id = s.server_id
     WHERE l.status IN (1, 2)
       AND (s.refreshed_at IS NULL OR s.refreshed_at < NOW() - INTERVAL '6 hours')
     ORDER BY s.refreshed_at ASC NULLS FIRST
     LIMIT LEAST(GREATEST(coalesce(p_limit, 20), 1), 200)
$$;

REVOKE ALL ON FUNCTION discordsh.service_stale_servers(INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_stale_servers(INTEGER) TO service_role;
ALTER FUNCTION discordsh.service_stale_servers(INTEGER) OWNER TO service_role;

-- The icon follows Discord, since the listing form does not take one; the
-- name stays the owner's. An invite that now leads to another guild is
-- read as dead: the listing names this guild, not whatever the code became.
CREATE FUNCTION discordsh.service_refresh_server(
    p_server_id      TEXT,
    p_alive          BOOLEAN,
    p_icon_url       TEXT DEFAULT NULL,
    p_member_count   BIGINT DEFAULT NULL,
    p_presence_count BIGINT DEFAULT NULL
)
RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF NOT coalesce(p_alive, false) THEN
        UPDATE discordsh.servers s
           SET invite_failures = LEAST(s.invite_failures + 1, 100),
               refreshed_at    = NOW()
         WHERE s.server_id = p_server_id;
        RETURN;
    END IF;

    UPDATE discordsh.servers s
       SET invite_failures = 0,
           refreshed_at    = NOW(),
           member_count    = coalesce(p_member_count, s.member_count),
           presence_count  = coalesce(p_presence_count, s.presence_count),
           is_online       = true
     WHERE s.server_id = p_server_id;

    IF p_icon_url IS NOT NULL AND discordsh.is_safe_url(p_icon_url) THEN
        UPDATE discordsh.listings l
           SET icon_url = p_icon_url
         WHERE l.listing_id = p_server_id
           AND l.icon_url IS DISTINCT FROM p_icon_url;
    END IF;
END;
$$;

COMMENT ON FUNCTION discordsh.service_refresh_server(TEXT, BOOLEAN, TEXT, BIGINT, BIGINT) IS
    'Internal: what the bot read of a guild through its invite, or that the invite is dead. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_refresh_server(TEXT, BOOLEAN, TEXT, BIGINT, BIGINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_refresh_server(TEXT, BOOLEAN, TEXT, BIGINT, BIGINT) TO service_role;
ALTER FUNCTION discordsh.service_refresh_server(TEXT, BOOLEAN, TEXT, BIGINT, BIGINT) OWNER TO service_role;

-- ===========================================
-- LANGUAGE — set apart from the submit and update signatures
-- ===========================================

CREATE FUNCTION discordsh.service_set_language(p_owner_id UUID, p_listing_id TEXT, p_language TEXT)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    UPDATE discordsh.listings l
       SET language = nullif(lower(btrim(p_language)), '')
     WHERE l.listing_id = p_listing_id AND l.owner_id = p_owner_id;
    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 'Listing not found.'::TEXT;
        RETURN;
    END IF;
    RETURN QUERY SELECT true, 'Language saved.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, 'Language must be a two-letter code.'::TEXT;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_set_language(UUID, TEXT, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_set_language(UUID, TEXT, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_set_language(UUID, TEXT, TEXT) OWNER TO service_role;

-- ===========================================
-- BOTS — submitted pending; staff make them live
-- ===========================================

CREATE FUNCTION discordsh.service_put_bot(
    p_owner_id           UUID,
    p_bot_id             TEXT,
    p_name               TEXT,
    p_summary            TEXT,
    p_description        TEXT DEFAULT NULL,
    p_icon_url           TEXT DEFAULT NULL,
    p_banner_url         TEXT DEFAULT NULL,
    p_categories         SMALLINT[] DEFAULT '{}',
    p_tags               TEXT[] DEFAULT '{}',
    p_slug               TEXT DEFAULT NULL,
    p_language           TEXT DEFAULT NULL,
    p_invite_permissions BIGINT DEFAULT 0,
    p_prefix             TEXT DEFAULT NULL,
    p_support_invite     TEXT DEFAULT NULL,
    p_website_url        TEXT DEFAULT NULL,
    p_source_url         TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, bot_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_owner   UUID;
    v_pending INTEGER;
BEGIN
    IF p_bot_id IS NULL OR p_bot_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid bot ID format.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtext('submit:' || p_owner_id::text));

    SELECT l.owner_id INTO v_owner
      FROM discordsh.listings l
     WHERE l.listing_id = p_bot_id
       FOR UPDATE;

    IF FOUND AND v_owner <> p_owner_id THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Bot already listed.'::TEXT;
        RETURN;
    END IF;

    IF NOT FOUND THEN
        SELECT count(*) INTO v_pending
          FROM discordsh.listings l
         WHERE l.owner_id = p_owner_id AND l.status = 2;
        IF v_pending >= 5 THEN
            RETURN QUERY SELECT false, NULL::TEXT,
                'Rate limit: max 5 pending submissions. Wait for review or remove a pending listing.'::TEXT;
            RETURN;
        END IF;

        INSERT INTO discordsh.listings (
            listing_id, kind, owner_id, slug, name, summary, description,
            icon_url, banner_url, categories, tags, language
        )
        VALUES (
            p_bot_id, 'bot', p_owner_id, p_slug, p_name, p_summary, p_description,
            p_icon_url, p_banner_url, coalesce(p_categories, '{}'), coalesce(p_tags, '{}'),
            nullif(lower(btrim(p_language)), '')
        );
        INSERT INTO discordsh.bots (
            bot_id, invite_permissions, prefix, support_invite, website_url, source_url
        )
        VALUES (
            p_bot_id, coalesce(p_invite_permissions, 0), p_prefix, p_support_invite,
            p_website_url, p_source_url
        );

        RETURN QUERY SELECT true, p_bot_id, 'Bot submitted. Staff will review it.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.listings l
       SET slug        = coalesce(p_slug, l.slug),
           name        = p_name,
           summary     = p_summary,
           description = p_description,
           icon_url    = p_icon_url,
           banner_url  = p_banner_url,
           categories  = coalesce(p_categories, '{}'),
           tags        = coalesce(p_tags, '{}'),
           language    = nullif(lower(btrim(p_language)), '')
     WHERE l.listing_id = p_bot_id;
    UPDATE discordsh.bots b
       SET invite_permissions = coalesce(p_invite_permissions, 0),
           prefix             = p_prefix,
           support_invite     = p_support_invite,
           website_url        = p_website_url,
           source_url         = p_source_url
     WHERE b.bot_id = p_bot_id;

    RETURN QUERY SELECT true, p_bot_id, 'Bot updated.'::TEXT;

EXCEPTION
    WHEN check_violation OR not_null_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT, ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'That slug is already in use.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_put_bot IS
    'Internal: submit a bot listing (pending until staff approve it) or update the caller''s own. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_put_bot(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT, TEXT, BIGINT, TEXT, TEXT, TEXT, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_put_bot(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT, TEXT, BIGINT, TEXT, TEXT, TEXT, TEXT)
    TO service_role;
ALTER FUNCTION discordsh.service_put_bot(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT, TEXT, BIGINT, TEXT, TEXT, TEXT, TEXT)
    OWNER TO service_role;

-- A bot reports its own counts with its listing's secret.
CREATE FUNCTION discordsh.service_post_bot_stats(
    p_bot_id       TEXT,
    p_secret       TEXT,
    p_server_count BIGINT,
    p_shard_count  INTEGER DEFAULT 0
)
RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF p_secret IS NULL OR NOT EXISTS (
        SELECT 1 FROM discordsh.listing_hooks h
         WHERE h.listing_id = p_bot_id AND h.secret = p_secret
    ) THEN
        RETURN false;
    END IF;

    UPDATE discordsh.bots b
       SET server_count = GREATEST(coalesce(p_server_count, b.server_count), 0),
           shard_count  = GREATEST(coalesce(p_shard_count, b.shard_count), 0),
           stats_at     = NOW()
     WHERE b.bot_id = p_bot_id;
    RETURN FOUND;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_post_bot_stats(TEXT, TEXT, BIGINT, INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_post_bot_stats(TEXT, TEXT, BIGINT, INTEGER) TO service_role;
ALTER FUNCTION discordsh.service_post_bot_stats(TEXT, TEXT, BIGINT, INTEGER) OWNER TO service_role;

-- ===========================================
-- LIST — one directory for both kinds
-- ===========================================

CREATE FUNCTION discordsh.service_list_listings(
    p_kind     TEXT     DEFAULT 'server',
    p_limit    INTEGER  DEFAULT 24,
    p_page     INTEGER  DEFAULT 1,
    p_sort     TEXT     DEFAULT 'votes',
    p_category SMALLINT DEFAULT NULL,
    p_query    TEXT     DEFAULT NULL,
    p_tag      TEXT     DEFAULT NULL,
    p_language TEXT     DEFAULT NULL,
    p_nsfw     BOOLEAN  DEFAULT false,
    p_featured BOOLEAN  DEFAULT false,
    p_month    DATE     DEFAULT NULL
)
RETURNS TABLE(
    listing_id     TEXT,
    kind           TEXT,
    slug           TEXT,
    name           TEXT,
    summary        TEXT,
    icon_url       TEXT,
    banner_url     TEXT,
    categories     SMALLINT[],
    tags           TEXT[],
    language       TEXT,
    vote_count     BIGINT,
    month_votes    BIGINT,
    featured       BOOLEAN,
    verified       BOOLEAN,
    created_at     TIMESTAMPTZ,
    bumped_at      TIMESTAMPTZ,
    invite_code    TEXT,
    member_count   BIGINT,
    presence_count BIGINT,
    server_count   BIGINT,
    total_count    BIGINT
)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_month DATE := coalesce(date_trunc('month', p_month)::date,
                             date_trunc('month', NOW() AT TIME ZONE 'UTC')::date);
    v_query tsquery := discordsh.listing_search_query(p_query);
    v_tag   TEXT := nullif(lower(btrim(p_tag)), '');
BEGIN
    p_kind  := CASE WHEN p_kind = 'bot' THEN 'bot' ELSE 'server' END;
    p_limit := LEAST(GREATEST(coalesce(p_limit, 24), 1), 50);
    p_page  := LEAST(GREATEST(coalesce(p_page, 1), 1), 10000);
    p_sort  := lower(coalesce(p_sort, 'votes'));
    IF p_sort NOT IN ('votes', 'top', 'members', 'online', 'newest', 'bumped', 'relevance') THEN
        p_sort := 'votes';
    END IF;
    IF p_sort = 'relevance' AND v_query IS NULL THEN
        p_sort := 'votes';
    END IF;

    RETURN QUERY
    SELECT l.listing_id, l.kind, l.slug, l.name, l.summary, l.icon_url, l.banner_url,
           l.categories, l.tags, l.language, l.vote_count, coalesce(m.votes, 0),
           coalesce(l.featured_until > NOW(), false),
           l.verified_at IS NOT NULL,
           l.created_at, l.bumped_at,
           s.invite_code, s.member_count, s.presence_count, b.server_count,
           count(*) OVER ()
      FROM discordsh.listings l
      LEFT JOIN discordsh.servers s ON s.server_id = l.listing_id
      LEFT JOIN discordsh.bots b ON b.bot_id = l.listing_id
      LEFT JOIN discordsh.listing_vote_months m
             ON m.listing_id = l.listing_id AND m.month = v_month
     WHERE l.kind = p_kind
       AND l.status = 1
       AND (l.kind <> 'server' OR s.invite_failures < 3)
       AND (coalesce(p_nsfw, false) OR NOT (l.categories @> ARRAY[12::smallint]))
       AND (p_category IS NULL OR l.categories @> ARRAY[p_category])
       AND (v_query IS NULL OR l.search @@ v_query)
       AND (v_tag IS NULL OR l.tags @> ARRAY[v_tag])
       AND (p_language IS NULL OR l.language = lower(p_language))
       AND (NOT coalesce(p_featured, false) OR l.featured_until > NOW())
     ORDER BY
        CASE WHEN p_sort = 'relevance' THEN ts_rank(l.search, v_query) END DESC NULLS LAST,
        CASE WHEN p_sort = 'votes'   THEN coalesce(m.votes, 0) END DESC NULLS LAST,
        CASE WHEN p_sort IN ('votes', 'top') THEN l.vote_count END DESC NULLS LAST,
        CASE WHEN p_sort = 'members' THEN coalesce(s.member_count, b.server_count) END DESC NULLS LAST,
        CASE WHEN p_sort = 'online'  THEN s.presence_count END DESC NULLS LAST,
        CASE WHEN p_sort = 'newest'  THEN l.created_at END DESC NULLS LAST,
        CASE WHEN p_sort = 'bumped'  THEN l.bumped_at END DESC NULLS LAST,
        l.created_at DESC,
        l.listing_id DESC
     LIMIT p_limit
    OFFSET (p_page - 1) * p_limit;
END;
$$;

COMMENT ON FUNCTION discordsh.service_list_listings IS
    'Internal: the directory for servers or bots with search, tag, language, category and featured filters. NSFW only when asked. votes sorts by p_month (default this UTC month). Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_list_listings(TEXT, INTEGER, INTEGER, TEXT, SMALLINT, TEXT, TEXT, TEXT, BOOLEAN, BOOLEAN, DATE)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_list_listings(TEXT, INTEGER, INTEGER, TEXT, SMALLINT, TEXT, TEXT, TEXT, BOOLEAN, BOOLEAN, DATE)
    TO service_role;
ALTER FUNCTION discordsh.service_list_listings(TEXT, INTEGER, INTEGER, TEXT, SMALLINT, TEXT, TEXT, TEXT, BOOLEAN, BOOLEAN, DATE)
    OWNER TO service_role;

-- Tags in use on live listings, most used first: what a tag cloud needs.
CREATE FUNCTION discordsh.service_popular_tags(p_kind TEXT DEFAULT 'server', p_limit INTEGER DEFAULT 40)
RETURNS TABLE(tag TEXT, uses BIGINT)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT t.tag, count(*)
      FROM discordsh.listings l
      CROSS JOIN LATERAL unnest(l.tags) AS t(tag)
     WHERE l.kind = CASE WHEN p_kind = 'bot' THEN 'bot' ELSE 'server' END
       AND l.status = 1
       AND NOT (l.categories @> ARRAY[12::smallint])
     GROUP BY t.tag
     ORDER BY count(*) DESC, t.tag
     LIMIT LEAST(GREATEST(coalesce(p_limit, 40), 1), 200)
$$;

REVOKE ALL ON FUNCTION discordsh.service_popular_tags(TEXT, INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_popular_tags(TEXT, INTEGER) TO service_role;
ALTER FUNCTION discordsh.service_popular_tags(TEXT, INTEGER) OWNER TO service_role;

-- ===========================================
-- ONE LISTING — its page
-- ===========================================

-- p_key is a snowflake or a slug. A listing that is not live is shown only
-- to its owner and to staff. The viewer's own rows ride along so a page
-- needs one call.
CREATE FUNCTION discordsh.service_get_listing(p_key TEXT, p_viewer UUID DEFAULT NULL)
RETURNS TABLE(
    listing_id         TEXT,
    kind               TEXT,
    slug               TEXT,
    name               TEXT,
    summary            TEXT,
    description        TEXT,
    icon_url           TEXT,
    banner_url         TEXT,
    categories         SMALLINT[],
    tags               TEXT[],
    language           TEXT,
    status             SMALLINT,
    vote_count         BIGINT,
    month_votes        BIGINT,
    featured           BOOLEAN,
    verified           BOOLEAN,
    created_at         TIMESTAMPTZ,
    updated_at         TIMESTAMPTZ,
    bumped_at          TIMESTAMPTZ,
    invite_code        TEXT,
    member_count       BIGINT,
    presence_count     BIGINT,
    invite_dead        BOOLEAN,
    invite_permissions BIGINT,
    prefix             TEXT,
    support_invite     TEXT,
    website_url        TEXT,
    source_url         TEXT,
    server_count       BIGINT,
    rating_avg         NUMERIC,
    rating_count       BIGINT,
    is_owner           BOOLEAN,
    is_staff           BOOLEAN,
    favorited          BOOLEAN,
    reminded           BOOLEAN,
    my_rating          SMALLINT,
    my_vote_at         TIMESTAMPTZ
)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_staff BOOLEAN := discordsh.is_moderator(p_viewer);
BEGIN
    RETURN QUERY
    SELECT l.listing_id, l.kind, l.slug, l.name, l.summary, l.description,
           l.icon_url, l.banner_url, l.categories, l.tags, l.language, l.status,
           l.vote_count, coalesce(m.votes, 0),
           coalesce(l.featured_until > NOW(), false),
           l.verified_at IS NOT NULL,
           l.created_at, l.updated_at, l.bumped_at,
           s.invite_code, s.member_count, s.presence_count,
           coalesce(s.invite_failures >= 3, false),
           b.invite_permissions, b.prefix, b.support_invite, b.website_url,
           b.source_url, b.server_count,
           rv.avg_rating, rv.n,
           p_viewer IS NOT NULL AND l.owner_id = p_viewer,
           v_staff,
           EXISTS (SELECT 1 FROM discordsh.favorites f
                    WHERE f.listing_id = l.listing_id AND f.user_id = p_viewer),
           EXISTS (SELECT 1 FROM discordsh.vote_reminders r
                    WHERE r.listing_id = l.listing_id AND r.user_id = p_viewer),
           (SELECT r.rating FROM discordsh.reviews r
             WHERE r.listing_id = l.listing_id AND r.user_id = p_viewer),
           (SELECT max(v.created_at) FROM discordsh.votes v
             WHERE v.listing_id = l.listing_id AND v.user_id = p_viewer)
      FROM discordsh.listings l
      LEFT JOIN discordsh.servers s ON s.server_id = l.listing_id
      LEFT JOIN discordsh.bots b ON b.bot_id = l.listing_id
      LEFT JOIN discordsh.listing_vote_months m
             ON m.listing_id = l.listing_id
            AND m.month = date_trunc('month', NOW() AT TIME ZONE 'UTC')::date
      CROSS JOIN LATERAL (
          SELECT round(avg(r.rating), 2) AS avg_rating, count(*) AS n
            FROM discordsh.reviews r
           WHERE r.listing_id = l.listing_id AND r.status = 1
      ) rv
     WHERE (CASE WHEN p_key ~ '^\d{17,20}$' THEN l.listing_id = p_key
                 ELSE l.slug = lower(p_key) END)
       AND (l.status = 1
            OR (p_viewer IS NOT NULL AND l.owner_id = p_viewer AND l.status <> 4)
            OR v_staff);
END;
$$;

COMMENT ON FUNCTION discordsh.service_get_listing(TEXT, UUID) IS
    'Internal: one listing by snowflake or slug, with its rating and the viewer''s own favorite, reminder, rating and last vote. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_get_listing(TEXT, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_get_listing(TEXT, UUID) TO service_role;
ALTER FUNCTION discordsh.service_get_listing(TEXT, UUID) OWNER TO service_role;

-- ===========================================
-- RLS — service role only on every new table
-- ===========================================

ALTER TABLE discordsh.moderation_log      ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.listing_stats_daily ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.bumps               ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.favorites           ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.reviews             ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.reports             ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.listing_hooks       ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.vote_reminders      ENABLE ROW LEVEL SECURITY;

CREATE POLICY service_role_full_access ON discordsh.moderation_log
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY service_role_full_access ON discordsh.listing_stats_daily
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY service_role_full_access ON discordsh.bumps
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY service_role_full_access ON discordsh.favorites
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY service_role_full_access ON discordsh.reviews
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY service_role_full_access ON discordsh.reports
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY service_role_full_access ON discordsh.listing_hooks
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY service_role_full_access ON discordsh.vote_reminders
    FOR ALL TO service_role USING (true) WITH CHECK (true);

REVOKE ALL ON discordsh.moderation_log, discordsh.listing_stats_daily, discordsh.bumps,
              discordsh.favorites, discordsh.reviews, discordsh.reports,
              discordsh.listing_hooks, discordsh.vote_reminders
    FROM PUBLIC, anon, authenticated;
GRANT ALL ON discordsh.moderation_log, discordsh.listing_stats_daily, discordsh.bumps,
             discordsh.favorites, discordsh.reviews, discordsh.reports,
             discordsh.listing_hooks, discordsh.vote_reminders
    TO service_role;

-- migrate:down

DROP FUNCTION discordsh.service_get_listing(TEXT, UUID);
DROP FUNCTION discordsh.service_popular_tags(TEXT, INTEGER);
DROP FUNCTION discordsh.service_list_listings(TEXT, INTEGER, INTEGER, TEXT, SMALLINT, TEXT, TEXT, TEXT, BOOLEAN, BOOLEAN, DATE);
DROP FUNCTION discordsh.service_post_bot_stats(TEXT, TEXT, BIGINT, INTEGER);
DROP FUNCTION discordsh.service_put_bot(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT, TEXT, BIGINT, TEXT, TEXT, TEXT, TEXT);
DROP FUNCTION discordsh.service_set_language(UUID, TEXT, TEXT);
DROP FUNCTION discordsh.service_refresh_server(TEXT, BOOLEAN, TEXT, BIGINT, BIGINT);
DROP FUNCTION discordsh.service_stale_servers(INTEGER);
DROP FUNCTION discordsh.service_mark_reminded(UUID, TEXT, TIMESTAMPTZ);
DROP FUNCTION discordsh.service_due_reminders(INTEGER);
DROP FUNCTION discordsh.service_set_reminder(UUID, TEXT, BOOLEAN);
DROP FUNCTION discordsh.service_hook_result(TEXT, SMALLINT);
DROP FUNCTION discordsh.service_vote_hook(TEXT, UUID);
DROP FUNCTION discordsh.service_set_hook(UUID, TEXT, TEXT, BOOLEAN);
DROP FUNCTION discordsh.service_get_hook(UUID, TEXT);
DROP FUNCTION discordsh.service_staff_set_review_status(UUID, TEXT, SMALLINT);
DROP FUNCTION discordsh.service_staff_feature(UUID, TEXT, TIMESTAMPTZ);
DROP FUNCTION discordsh.service_staff_dismiss_reports(UUID, TEXT);
DROP FUNCTION discordsh.service_staff_set_status(UUID, TEXT, SMALLINT, TEXT);
DROP FUNCTION discordsh.service_staff_queue(UUID, INTEGER);
DROP FUNCTION discordsh.service_report_listing(UUID, TEXT, SMALLINT, TEXT);
DROP FUNCTION discordsh.service_list_reviews(TEXT, INTEGER, INTEGER);
DROP FUNCTION discordsh.service_reply_review(UUID, TEXT, TEXT);
DROP FUNCTION discordsh.service_delete_review(UUID, TEXT);
DROP FUNCTION discordsh.service_put_review(UUID, TEXT, SMALLINT, TEXT);
DROP FUNCTION discordsh.service_set_favorite(UUID, TEXT, BOOLEAN);
DROP FUNCTION discordsh.service_bump_listing(TEXT, UUID);
DROP FUNCTION discordsh.service_listing_stats(UUID, TEXT, INTEGER);
DROP FUNCTION discordsh.service_record_event(TEXT, TEXT);

DROP TRIGGER trg_discordsh_votes_daily ON discordsh.votes;
DROP FUNCTION discordsh.trg_votes_daily();
DROP FUNCTION discordsh.count_stat(TEXT, TEXT, TIMESTAMPTZ);

DROP TABLE discordsh.vote_reminders;
DROP TABLE discordsh.listing_hooks;
DROP TABLE discordsh.reports;
DROP TABLE discordsh.reviews;
DROP TABLE discordsh.favorites;
DROP TABLE discordsh.bumps;
DROP TABLE discordsh.listing_stats_daily;
DROP TABLE discordsh.moderation_log;
DROP FUNCTION discordsh.is_moderator(UUID);

DROP TRIGGER trg_discordsh_servers_invite_changed ON discordsh.servers;
DROP FUNCTION discordsh.trg_servers_invite_changed();
DROP INDEX discordsh.idx_discordsh_servers_refresh;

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

ALTER TABLE discordsh.servers
    DROP COLUMN presence_count,
    DROP COLUMN refreshed_at,
    DROP COLUMN invite_failures;

DROP TRIGGER trg_discordsh_listings_updated_at ON discordsh.listings;
CREATE TRIGGER trg_discordsh_listings_updated_at
    BEFORE UPDATE ON discordsh.listings
    FOR EACH ROW
    WHEN ((OLD.slug, OLD.name, OLD.summary, OLD.description, OLD.icon_url,
           OLD.banner_url, OLD.categories, OLD.tags)
          IS DISTINCT FROM
          (NEW.slug, NEW.name, NEW.summary, NEW.description, NEW.icon_url,
           NEW.banner_url, NEW.categories, NEW.tags))
    EXECUTE FUNCTION discordsh.trg_servers_updated_at();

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

DROP INDEX discordsh.idx_discordsh_listings_featured;
DROP INDEX discordsh.idx_discordsh_listings_language;
DROP INDEX discordsh.idx_discordsh_listings_search;

ALTER TABLE discordsh.listings
    DROP COLUMN search,
    DROP COLUMN featured_until,
    DROP COLUMN language;

DROP FUNCTION discordsh.listing_search_query(TEXT);
DROP FUNCTION discordsh.listing_search_doc(TEXT, TEXT, TEXT, TEXT[]);

-- ============================================================
-- DISCORDSH VOTES — User votes for directory listings, servers and bots
--
-- Rate limiting:
--   - 12-hour cooldown per user per listing
--   - 50 votes per user per 24-hour rolling window (anti vote-bomb)
--
-- vote_count on listings and the per-month count in listing_vote_months
-- are denormalized via triggers.
--
-- Function convention (matches mc schema pattern):
--   service_cast_vote(listing_id, user_id) — service_role only, behind kbve-ballot
--
-- Security:
--   - Advisory lock prevents concurrent vote race conditions
--   - service_cast_vote validates listing exists and is active
--   - All trigger functions: REVOKE from PUBLIC, owned by service_role
--   - Votes table: no access for anon/authenticated
--
-- Depends on: discordsh_servers.sql (discordsh.listings table)
-- ============================================================

BEGIN;

-- ===========================================
-- TABLE: discordsh.votes
--
-- Every vote is kept, so a month can be counted. Not readable by anon or
-- authenticated: discordsh is a PostgREST schema and a row names its voter.
-- ===========================================

CREATE TABLE IF NOT EXISTS discordsh.votes (
    id              TEXT PRIMARY KEY DEFAULT public.gen_ulid(),
    listing_id      TEXT NOT NULL REFERENCES discordsh.listings(listing_id) ON DELETE CASCADE,
    user_id         UUID NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

COMMENT ON TABLE discordsh.votes IS
    'Every vote cast for a listing. 12h cooldown per listing + 50/day global cap enforced by service_cast_vote.';

-- The cooldown lookup: a voter's latest vote for one listing.
CREATE INDEX IF NOT EXISTS idx_discordsh_votes_listing_user
    ON discordsh.votes (listing_id, user_id, created_at DESC);

-- User daily vote count lookup (for rate limit check)
CREATE INDEX IF NOT EXISTS idx_discordsh_votes_user_daily
    ON discordsh.votes (user_id, created_at DESC);

-- ===========================================
-- TABLE: discordsh.listing_vote_months
--
-- The monthly board: a month's rows are its standings, and a new month
-- starts at zero with no reset job. listings.vote_count is all-time.
-- ===========================================

CREATE TABLE IF NOT EXISTS discordsh.listing_vote_months (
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

ALTER TABLE discordsh.listing_vote_months ENABLE ROW LEVEL SECURITY;

CREATE POLICY service_role_full_access ON discordsh.listing_vote_months
    FOR ALL TO service_role USING (true) WITH CHECK (true);

REVOKE ALL ON discordsh.listing_vote_months FROM PUBLIC, anon, authenticated;
GRANT ALL ON discordsh.listing_vote_months TO service_role;

-- ===========================================
-- TRIGGER: timestamp protection (created_at only)
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.trg_votes_protect_created_at()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        NEW.created_at := NOW();
    ELSIF TG_OP = 'UPDATE' THEN
        NEW.created_at := OLD.created_at;
    END IF;
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.trg_votes_protect_created_at() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.trg_votes_protect_created_at() TO service_role;
ALTER FUNCTION discordsh.trg_votes_protect_created_at() OWNER TO service_role;

DROP TRIGGER IF EXISTS trg_discordsh_votes_protect_created_at ON discordsh.votes;
CREATE TRIGGER trg_discordsh_votes_protect_created_at
    BEFORE INSERT OR UPDATE ON discordsh.votes
    FOR EACH ROW
    EXECUTE FUNCTION discordsh.trg_votes_protect_created_at();

-- ===========================================
-- TRIGGER: vote_count and the month, on listings
-- ===========================================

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

REVOKE ALL ON FUNCTION discordsh.trg_votes_counter() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.trg_votes_counter() TO service_role;
ALTER FUNCTION discordsh.trg_votes_counter() OWNER TO service_role;

DROP TRIGGER IF EXISTS trg_discordsh_votes_counter ON discordsh.votes;
CREATE TRIGGER trg_discordsh_votes_counter
    AFTER INSERT OR DELETE ON discordsh.votes
    FOR EACH ROW
    EXECUTE FUNCTION discordsh.trg_votes_counter();

-- ===========================================
-- CAST VOTE — one path for servers and bots
--
-- Rate limits:
--   1. Per-listing cooldown: 12 hours per user per listing
--   2. Daily cap: 50 votes per user per 24-hour rolling window
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.service_cast_vote(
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
    'Internal: cast a vote for a server or bot listing with 12h per-listing cooldown + 50/day global cap. Advisory-locked.';

REVOKE ALL ON FUNCTION discordsh.service_cast_vote(TEXT, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_cast_vote(TEXT, UUID) TO service_role;
ALTER FUNCTION discordsh.service_cast_vote(TEXT, UUID) OWNER TO service_role;

-- ===========================================
-- RLS
-- ===========================================

ALTER TABLE discordsh.votes ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS "service_role_full_access" ON discordsh.votes;

CREATE POLICY "service_role_full_access" ON discordsh.votes
    FOR ALL TO service_role USING (true) WITH CHECK (true);

-- No policies for anon or authenticated
REVOKE ALL ON discordsh.votes FROM PUBLIC, anon, authenticated;
GRANT ALL ON discordsh.votes TO service_role;
-- The counters follow inserts and deletes; an edited or truncated vote
-- would leave them wrong.
REVOKE UPDATE, TRUNCATE ON discordsh.votes FROM service_role;

-- ===========================================
-- VERIFICATION
-- ===========================================

DO $$
BEGIN
    PERFORM set_config('search_path', '', true);

    -- Verify table exists
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.tables
        WHERE table_schema = 'discordsh' AND table_name = 'votes'
    ) THEN
        RAISE EXCEPTION 'discordsh.votes table creation failed';
    END IF;

    -- Verify functions exist
    PERFORM 'discordsh.service_cast_vote(text, uuid)'::regprocedure;
    PERFORM 'discordsh.trg_votes_protect_created_at()'::regprocedure;
    PERFORM 'discordsh.trg_votes_counter()'::regprocedure;

    -- Verify service_role can execute service function
    IF NOT has_function_privilege('service_role', 'discordsh.service_cast_vote(text, uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'service_role must have execute on discordsh.service_cast_vote';
    END IF;

    -- Verify anon CANNOT execute any vote functions
    IF has_function_privilege('anon', 'discordsh.service_cast_vote(text, uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'anon must NOT have execute on discordsh.service_cast_vote';
    END IF;

    -- Verify authenticated CANNOT execute service function directly
    IF has_function_privilege('authenticated', 'discordsh.service_cast_vote(text, uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'authenticated must NOT have execute on discordsh.service_cast_vote';
    END IF;

    IF has_table_privilege('anon', 'discordsh.votes', 'SELECT')
       OR has_table_privilege('authenticated', 'discordsh.votes', 'SELECT') THEN
        RAISE EXCEPTION 'votes name their voter; anon and authenticated must NOT read them';
    END IF;

    -- Verify authenticated CANNOT insert/delete votes directly
    IF has_table_privilege('authenticated', 'discordsh.votes', 'INSERT') THEN
        RAISE EXCEPTION 'authenticated must NOT have INSERT on discordsh.votes';
    END IF;

    IF has_table_privilege('authenticated', 'discordsh.votes', 'DELETE') THEN
        RAISE EXCEPTION 'authenticated must NOT have DELETE on discordsh.votes';
    END IF;

    -- Verify ownership
    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.service_cast_vote(text, uuid)'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.service_cast_vote must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.trg_votes_counter()'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.trg_votes_counter must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.trg_votes_protect_created_at()'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.trg_votes_protect_created_at must be owned by service_role';
    END IF;

    RAISE NOTICE 'discordsh_votes.sql: votes table, and service_cast_vote verified successfully.';
END;
$$ LANGUAGE plpgsql;

COMMIT;

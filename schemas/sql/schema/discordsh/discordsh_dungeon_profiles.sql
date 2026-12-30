-- ============================================================
-- DISCORDSH DUNGEON PROFILES — Player persistence for dungeon game
--
-- Two tables:
--   dungeon_profiles  — one row per Discord user (persistent state)
--   dungeon_runs      — append-only session history (enforced by trigger)
--
-- Security:
--   - Bot-only (service_role): no proxy functions needed
--   - anon/authenticated have NO access (dungeon data is private)
--   - All writes go through service functions with advisory locks
--   - service_role has full access via RLS bypass
--   - dungeon_runs is append-only (UPDATE/DELETE blocked by trigger)
--
-- Depends on: discordsh_servers.sql (discordsh schema + permissions)
-- ============================================================

BEGIN;

-- ===========================================
-- VALIDATION FUNCTION: inventory shape
--
-- Validates JSONB is an array of {item_id: string, qty: number >= 1}.
-- Uses jsonb_array_elements (portable across PG 14+).
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.is_valid_inventory(inv JSONB)
RETURNS BOOLEAN
LANGUAGE plpgsql IMMUTABLE
SET search_path = ''
AS $$
DECLARE
    elem JSONB;
BEGIN
    IF inv IS NULL THEN RETURN true; END IF;
    IF jsonb_typeof(inv) != 'array' THEN RETURN false; END IF;

    FOR elem IN SELECT value FROM jsonb_array_elements(inv)
    LOOP
        IF jsonb_typeof(elem) != 'object'
            OR NOT (elem ? 'item_id')
            OR NOT (elem ? 'qty')
            OR jsonb_typeof(elem->'item_id') != 'string'
            OR jsonb_typeof(elem->'qty') != 'number'
            OR (elem->>'qty')::numeric < 1
        THEN
            RETURN false;
        END IF;
    END LOOP;

    RETURN true;
END;
$$;

-- ===========================================
-- TABLE: discordsh.dungeon_profiles
--
-- One row per Discord user. Keyed on discord_id (BIGINT snowflake),
-- NOT auth.users UUID, so both Members and Guests get persistence.
-- ===========================================

CREATE TABLE IF NOT EXISTS discordsh.dungeon_profiles (
    discord_id              BIGINT PRIMARY KEY
                            CHECK (discord_id > 0),
    discord_name            TEXT NOT NULL
                            CHECK (char_length(discord_name) BETWEEN 1 AND 100),

    -- Class: maps to DungeonClass proto enum (1=warrior, 2=rogue, 3=cleric)
    class_id                SMALLINT NOT NULL DEFAULT 1
                            CHECK (class_id BETWEEN 1 AND 3),

    -- Progression
    level                   SMALLINT NOT NULL DEFAULT 1
                            CHECK (level >= 1),
    xp                      INT NOT NULL DEFAULT 0
                            CHECK (xp >= 0),
    xp_to_next              INT NOT NULL DEFAULT 100
                            CHECK (xp_to_next > 0),

    -- Economy
    gold                    INT NOT NULL DEFAULT 0
                            CHECK (gold >= 0),

    -- Lifetime stats (monotonically increasing)
    lifetime_kills          INT NOT NULL DEFAULT 0 CHECK (lifetime_kills >= 0),
    lifetime_gold_earned    INT NOT NULL DEFAULT 0 CHECK (lifetime_gold_earned >= 0),
    lifetime_rooms_cleared  INT NOT NULL DEFAULT 0 CHECK (lifetime_rooms_cleared >= 0),
    lifetime_bosses_defeated INT NOT NULL DEFAULT 0 CHECK (lifetime_bosses_defeated >= 0),
    lifetime_deaths         INT NOT NULL DEFAULT 0 CHECK (lifetime_deaths >= 0),
    lifetime_victories      INT NOT NULL DEFAULT 0 CHECK (lifetime_victories >= 0),
    lifetime_escapes        INT NOT NULL DEFAULT 0 CHECK (lifetime_escapes >= 0),

    -- Equipment (gear IDs or NULL, length-bounded)
    weapon                  TEXT
                            CHECK (weapon IS NULL OR char_length(weapon) BETWEEN 1 AND 100),
    armor_gear              TEXT
                            CHECK (armor_gear IS NULL OR char_length(armor_gear) BETWEEN 1 AND 100),

    -- Inventory: JSONB array of {item_id, qty} objects — shape-validated
    inventory               JSONB NOT NULL DEFAULT '[]'::JSONB
                            CHECK (discordsh.is_valid_inventory(inventory)),

    -- Completed quest slugs
    completed_quests        TEXT[] NOT NULL DEFAULT '{}',

    -- Timestamps
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at              TIMESTAMPTZ,

    -- Cross-platform: shared with isometric game
    skills                  JSONB NOT NULL DEFAULT '{}'::JSONB,
    faction_standing        JSONB NOT NULL DEFAULT '{}'::JSONB,
    auth_user_id            UUID UNIQUE,

    -- Mode lock: prevents simultaneous Discord + isometric play
    -- Enforced via service_claim_mode/service_release_mode RPCs.
    -- Stale claims (>30 min) are auto-overridable.
    active_mode             TEXT
                            CHECK (active_mode IS NULL OR active_mode IN ('discord', 'isometric')),
    active_mode_session_id  TEXT,
    active_mode_started_at  TIMESTAMPTZ
);

COMMENT ON TABLE discordsh.dungeon_profiles IS
    'Persistent dungeon player profiles — one per Discord user, keyed on snowflake ID';
COMMENT ON COLUMN discordsh.dungeon_profiles.discord_id IS
    'Discord snowflake (u64 stored as BIGINT)';
COMMENT ON COLUMN discordsh.dungeon_profiles.class_id IS
    'DungeonClass proto enum: 1=warrior, 2=rogue, 3=cleric';
COMMENT ON COLUMN discordsh.dungeon_profiles.inventory IS
    'JSONB array: [{item_id: string, qty: int}, ...] — shape-validated via CHECK';
COMMENT ON COLUMN discordsh.dungeon_profiles.skills IS
    'Serialized bevy_skills::SkillProfile — shared across Discord and isometric game';
COMMENT ON COLUMN discordsh.dungeon_profiles.faction_standing IS
    'Faction reputation: {"crystal-order": 25, "shadow-court": -10, "deep-wardens": 50}';
COMMENT ON COLUMN discordsh.dungeon_profiles.auth_user_id IS
    'Optional link to auth.users(id) — enables isometric game to load this profile via JWT';
COMMENT ON COLUMN discordsh.dungeon_profiles.active_mode IS
    'Currently active play mode: discord or isometric. NULL means no active session. '
    'Enforced via service_claim_mode/service_release_mode RPCs to prevent data races '
    'when the same player has Discord dungeon and isometric game open simultaneously.';
COMMENT ON COLUMN discordsh.dungeon_profiles.active_mode_session_id IS
    'Opaque session identifier owned by the claiming client. Used by service_release_mode '
    'to verify the caller still owns the lock before releasing.';
COMMENT ON COLUMN discordsh.dungeon_profiles.active_mode_started_at IS
    'When the active mode was claimed. Stale claims (older than MODE_LOCK_TTL_MINUTES) can be force-overridden by the next claimant.';

-- Index for isometric game profile lookup by auth user
CREATE INDEX IF NOT EXISTS idx_discordsh_dungeon_profiles_auth_user
    ON discordsh.dungeon_profiles (auth_user_id)
    WHERE auth_user_id IS NOT NULL;

-- Explicit revoke for defense in depth
REVOKE ALL ON discordsh.dungeon_profiles FROM PUBLIC, anon, authenticated;

-- Validation function ownership/grants
REVOKE ALL ON FUNCTION discordsh.is_valid_inventory(JSONB) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.is_valid_inventory(JSONB) TO service_role;
ALTER FUNCTION discordsh.is_valid_inventory(JSONB) OWNER TO service_role;

-- ===========================================
-- TABLE: discordsh.dungeon_runs
--
-- Append-only session history. One row per completed dungeon session.
-- UPDATE/DELETE blocked by trigger to enforce append-only semantics.
-- ===========================================

CREATE TABLE IF NOT EXISTS discordsh.dungeon_runs (
    id                      BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    discord_id              BIGINT NOT NULL
                            REFERENCES discordsh.dungeon_profiles(discord_id) ON DELETE CASCADE,

    -- Outcome: maps to DungeonOutcome proto enum (1=victory, 2=defeated, 3=escaped, 4=expired)
    outcome                 SMALLINT NOT NULL
                            CHECK (outcome BETWEEN 1 AND 4),

    -- Session stats
    rooms_cleared           INT NOT NULL DEFAULT 0 CHECK (rooms_cleared >= 0),
    kills                   INT NOT NULL DEFAULT 0 CHECK (kills >= 0),
    gold_earned             INT NOT NULL DEFAULT 0 CHECK (gold_earned >= 0),
    gold_lost               INT NOT NULL DEFAULT 0 CHECK (gold_lost >= 0),
    bosses_defeated         INT NOT NULL DEFAULT 0 CHECK (bosses_defeated >= 0),
    xp_earned               INT NOT NULL DEFAULT 0 CHECK (xp_earned >= 0),
    level_at_end            SMALLINT NOT NULL DEFAULT 1 CHECK (level_at_end >= 1),

    -- Wall time of session (seconds)
    duration_secs           INT CHECK (duration_secs IS NULL OR duration_secs >= 0),

    -- When the run ended
    ended_at                TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

COMMENT ON TABLE discordsh.dungeon_runs IS
    'Append-only dungeon session history — one row per completed run. UPDATE/DELETE blocked by trigger.';
COMMENT ON COLUMN discordsh.dungeon_runs.outcome IS
    'DungeonOutcome proto enum: 1=victory, 2=defeated, 3=escaped, 4=expired';

-- Explicit revoke for defense in depth
REVOKE ALL ON discordsh.dungeon_runs FROM PUBLIC, anon, authenticated;

-- ===========================================
-- GRANT table privileges to service_role
--
-- service_role needs direct table access for SECURITY DEFINER functions
-- to work in production. Without these grants, every service_* RPC fails
-- with "permission denied for table dungeon_profiles" because the function
-- owner can't read the underlying tables, even with the RLS policy below.
--
-- Local dev hides this because the local service_role is a superuser stub
-- (init/00-roles.sql) that bypasses all checks. Production has proper
-- role isolation, so explicit GRANTs are required.
--
-- The functions stay service_role-owned (not postgres) so SECURITY DEFINER
-- bounds the blast radius — no privilege escalation surface.
-- ===========================================

-- Production's owner; owning them keeps the schema-wide GRANT ALL off.
ALTER TABLE discordsh.dungeon_profiles OWNER TO supabase_admin;
ALTER TABLE discordsh.dungeon_runs OWNER TO supabase_admin;
REVOKE ALL ON discordsh.dungeon_profiles FROM service_role;
REVOKE ALL ON discordsh.dungeon_runs FROM service_role;
REVOKE ALL ON SEQUENCE discordsh.dungeon_runs_id_seq FROM service_role;
GRANT SELECT, INSERT, UPDATE, DELETE ON discordsh.dungeon_profiles TO service_role;
GRANT SELECT, INSERT, UPDATE, DELETE ON discordsh.dungeon_runs TO service_role;

-- ===========================================
-- INDEXES
-- ===========================================

-- Personal history (most recent first)
CREATE INDEX IF NOT EXISTS idx_discordsh_dungeon_runs_history
    ON discordsh.dungeon_runs (discord_id, ended_at DESC);

-- Leaderboard: by XP/level (with deterministic tie-breaker)
CREATE INDEX IF NOT EXISTS idx_discordsh_dungeon_profiles_lb_xp
    ON discordsh.dungeon_profiles (level DESC, xp DESC, discord_id ASC);

-- Leaderboard: by kills
CREATE INDEX IF NOT EXISTS idx_discordsh_dungeon_profiles_lb_kills
    ON discordsh.dungeon_profiles (lifetime_kills DESC, discord_id ASC);

-- Leaderboard: by bosses
CREATE INDEX IF NOT EXISTS idx_discordsh_dungeon_profiles_lb_bosses
    ON discordsh.dungeon_profiles (lifetime_bosses_defeated DESC, discord_id ASC);

-- Leaderboard: by rooms
CREATE INDEX IF NOT EXISTS idx_discordsh_dungeon_profiles_lb_rooms
    ON discordsh.dungeon_profiles (lifetime_rooms_cleared DESC, discord_id ASC);

-- Leaderboard: by gold
CREATE INDEX IF NOT EXISTS idx_discordsh_dungeon_profiles_lb_gold
    ON discordsh.dungeon_profiles (lifetime_gold_earned DESC, discord_id ASC);

-- ===========================================
-- TRIGGER: auto-update updated_at on profiles
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.trg_dungeon_profiles_updated_at()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    NEW.updated_at = NOW();
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.trg_dungeon_profiles_updated_at() FROM PUBLIC, anon, authenticated;
ALTER FUNCTION discordsh.trg_dungeon_profiles_updated_at() OWNER TO service_role;

DROP TRIGGER IF EXISTS trg_discordsh_dungeon_profiles_updated_at ON discordsh.dungeon_profiles;
CREATE TRIGGER trg_discordsh_dungeon_profiles_updated_at
    BEFORE UPDATE ON discordsh.dungeon_profiles
    FOR EACH ROW
    EXECUTE FUNCTION discordsh.trg_dungeon_profiles_updated_at();

-- ===========================================
-- TRIGGER: protect timestamps on profiles
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.trg_dungeon_profiles_protect_timestamps()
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

REVOKE ALL ON FUNCTION discordsh.trg_dungeon_profiles_protect_timestamps() FROM PUBLIC, anon, authenticated;
ALTER FUNCTION discordsh.trg_dungeon_profiles_protect_timestamps() OWNER TO service_role;

DROP TRIGGER IF EXISTS trg_discordsh_dungeon_profiles_protect_timestamps ON discordsh.dungeon_profiles;
CREATE TRIGGER trg_discordsh_dungeon_profiles_protect_timestamps
    BEFORE INSERT OR UPDATE ON discordsh.dungeon_profiles
    FOR EACH ROW
    EXECUTE FUNCTION discordsh.trg_dungeon_profiles_protect_timestamps();

-- ===========================================
-- TRIGGER: protect ended_at on runs
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.trg_dungeon_runs_protect_ended_at()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        NEW.ended_at := NOW();
    ELSIF TG_OP = 'UPDATE' THEN
        NEW.ended_at := OLD.ended_at;
    END IF;
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.trg_dungeon_runs_protect_ended_at() FROM PUBLIC, anon, authenticated;
ALTER FUNCTION discordsh.trg_dungeon_runs_protect_ended_at() OWNER TO service_role;

DROP TRIGGER IF EXISTS trg_discordsh_dungeon_runs_protect_ended_at ON discordsh.dungeon_runs;
CREATE TRIGGER trg_discordsh_dungeon_runs_protect_ended_at
    BEFORE INSERT OR UPDATE ON discordsh.dungeon_runs
    FOR EACH ROW
    EXECUTE FUNCTION discordsh.trg_dungeon_runs_protect_ended_at();

-- ===========================================
-- TRIGGER: append-only enforcement on runs
--
-- Blocks UPDATE and DELETE on dungeon_runs.
-- Only INSERT is allowed, matching the stated design.
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.trg_dungeon_runs_append_only()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'DELETE' AND pg_catalog.pg_trigger_depth() > 1 THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'discordsh.dungeon_runs is append-only'
        USING ERRCODE = '23514';
END;
$$;

REVOKE ALL ON FUNCTION discordsh.trg_dungeon_runs_append_only() FROM PUBLIC, anon, authenticated;
ALTER FUNCTION discordsh.trg_dungeon_runs_append_only() OWNER TO service_role;

DROP TRIGGER IF EXISTS trg_discordsh_dungeon_runs_append_only ON discordsh.dungeon_runs;
CREATE TRIGGER trg_discordsh_dungeon_runs_append_only
    BEFORE UPDATE OR DELETE ON discordsh.dungeon_runs
    FOR EACH ROW
    EXECUTE FUNCTION discordsh.trg_dungeon_runs_append_only();

-- ===========================================
-- RLS — Bot-only, no public access
-- ===========================================

ALTER TABLE discordsh.dungeon_profiles ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.dungeon_runs ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS "service_role_full_access" ON discordsh.dungeon_profiles;
CREATE POLICY "service_role_full_access" ON discordsh.dungeon_profiles
    FOR ALL TO service_role USING (true) WITH CHECK (true);

DROP POLICY IF EXISTS "service_role_full_access" ON discordsh.dungeon_runs;
CREATE POLICY "service_role_full_access" ON discordsh.dungeon_runs
    FOR ALL TO service_role USING (true) WITH CHECK (true);

-- No grants to anon or authenticated — dungeon data is private to the bot

-- ===========================================
-- SERVICE FUNCTION: Load profile
--
-- Returns a single profile row or empty result set.
-- Called by the bot's ProfileStore via PostgREST RPC.
-- ===========================================

DROP FUNCTION IF EXISTS discordsh.service_load_profile(BIGINT);

CREATE OR REPLACE FUNCTION discordsh.service_load_profile(
    p_discord_id BIGINT
)
RETURNS TABLE(
    discord_id BIGINT,
    discord_name TEXT,
    class_id SMALLINT,
    level SMALLINT,
    xp INT,
    xp_to_next INT,
    gold INT,
    lifetime_kills INT,
    lifetime_gold_earned INT,
    lifetime_rooms_cleared INT,
    lifetime_bosses_defeated INT,
    lifetime_deaths INT,
    lifetime_victories INT,
    lifetime_escapes INT,
    weapon TEXT,
    armor_gear TEXT,
    inventory JSONB,
    completed_quests TEXT[],
    skills JSONB,
    faction_standing JSONB,
    auth_user_id UUID,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    RETURN QUERY
    SELECT
        p.discord_id,
        p.discord_name,
        p.class_id,
        p.level,
        p.xp,
        p.xp_to_next,
        p.gold,
        p.lifetime_kills,
        p.lifetime_gold_earned,
        p.lifetime_rooms_cleared,
        p.lifetime_bosses_defeated,
        p.lifetime_deaths,
        p.lifetime_victories,
        p.lifetime_escapes,
        p.weapon,
        p.armor_gear,
        p.inventory,
        p.completed_quests,
        p.skills,
        p.faction_standing,
        p.auth_user_id,
        p.created_at,
        p.updated_at
    FROM discordsh.dungeon_profiles p
    WHERE p.discord_id = p_discord_id;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_load_profile(BIGINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_load_profile(BIGINT) TO service_role;
ALTER FUNCTION discordsh.service_load_profile(BIGINT) OWNER TO service_role;

-- ===========================================
-- SERVICE FUNCTION: Upsert profile + insert run
--
-- Atomic: upserts the player profile and appends a run log entry.
-- Uses advisory lock on discord_id (single BIGINT form) to prevent
-- concurrent save races (e.g., timeout cleanup vs explicit /dungeon end).
-- ===========================================

DROP FUNCTION IF EXISTS discordsh.service_upsert_profile(
    BIGINT, TEXT, SMALLINT, SMALLINT, INT, INT, INT,
    INT, INT, INT, INT, INT, INT, INT,
    TEXT, TEXT, JSONB, TEXT[],
    SMALLINT, INT, INT, INT, INT, INT, INT, SMALLINT, INT
);

CREATE OR REPLACE FUNCTION discordsh.service_upsert_profile(
    -- Profile fields
    p_discord_id            BIGINT,
    p_discord_name          TEXT,
    p_class_id              SMALLINT,
    p_level                 SMALLINT,
    p_xp                    INT,
    p_xp_to_next            INT,
    p_gold                  INT,
    p_lifetime_kills        INT,
    p_lifetime_gold_earned  INT,
    p_lifetime_rooms_cleared INT,
    p_lifetime_bosses_defeated INT,
    p_lifetime_deaths       INT,
    p_lifetime_victories    INT,
    p_lifetime_escapes      INT,
    p_weapon                TEXT DEFAULT NULL,
    p_armor_gear            TEXT DEFAULT NULL,
    p_inventory             JSONB DEFAULT '[]'::JSONB,
    p_completed_quests      TEXT[] DEFAULT '{}',
    p_skills                JSONB DEFAULT '{}'::JSONB,
    p_faction_standing      JSONB DEFAULT '{}'::JSONB,
    -- Run fields
    p_run_outcome           SMALLINT DEFAULT NULL,
    p_run_rooms_cleared     INT DEFAULT 0,
    p_run_kills             INT DEFAULT 0,
    p_run_gold_earned       INT DEFAULT 0,
    p_run_gold_lost         INT DEFAULT 0,
    p_run_bosses_defeated   INT DEFAULT 0,
    p_run_xp_earned         INT DEFAULT 0,
    p_run_level_at_end      SMALLINT DEFAULT 1,
    p_run_duration_secs     INT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    -- Advisory lock: serialize saves per player using discord_id directly
    PERFORM pg_advisory_xact_lock(p_discord_id);

    -- Upsert profile
    INSERT INTO discordsh.dungeon_profiles (
        discord_id, discord_name, class_id, level, xp, xp_to_next, gold,
        lifetime_kills, lifetime_gold_earned, lifetime_rooms_cleared,
        lifetime_bosses_defeated, lifetime_deaths, lifetime_victories,
        lifetime_escapes, weapon, armor_gear, inventory, completed_quests,
        skills, faction_standing
    )
    VALUES (
        p_discord_id, p_discord_name, p_class_id, p_level, p_xp, p_xp_to_next, p_gold,
        p_lifetime_kills, p_lifetime_gold_earned, p_lifetime_rooms_cleared,
        p_lifetime_bosses_defeated, p_lifetime_deaths, p_lifetime_victories,
        p_lifetime_escapes, p_weapon, p_armor_gear, p_inventory, p_completed_quests,
        p_skills, p_faction_standing
    )
    ON CONFLICT (discord_id) DO UPDATE SET
        discord_name            = EXCLUDED.discord_name,
        class_id                = EXCLUDED.class_id,
        level                   = EXCLUDED.level,
        xp                      = EXCLUDED.xp,
        xp_to_next              = EXCLUDED.xp_to_next,
        gold                    = EXCLUDED.gold,
        lifetime_kills          = EXCLUDED.lifetime_kills,
        lifetime_gold_earned    = EXCLUDED.lifetime_gold_earned,
        lifetime_rooms_cleared  = EXCLUDED.lifetime_rooms_cleared,
        lifetime_bosses_defeated = EXCLUDED.lifetime_bosses_defeated,
        lifetime_deaths         = EXCLUDED.lifetime_deaths,
        lifetime_victories      = EXCLUDED.lifetime_victories,
        lifetime_escapes        = EXCLUDED.lifetime_escapes,
        weapon                  = EXCLUDED.weapon,
        armor_gear              = EXCLUDED.armor_gear,
        inventory               = EXCLUDED.inventory,
        completed_quests        = EXCLUDED.completed_quests,
        skills                  = EXCLUDED.skills,
        faction_standing        = EXCLUDED.faction_standing;

    -- Insert run log (if outcome provided)
    IF p_run_outcome IS NOT NULL THEN
        INSERT INTO discordsh.dungeon_runs (
            discord_id, outcome, rooms_cleared, kills,
            gold_earned, gold_lost, bosses_defeated,
            xp_earned, level_at_end, duration_secs
        )
        VALUES (
            p_discord_id, p_run_outcome, p_run_rooms_cleared, p_run_kills,
            p_run_gold_earned, p_run_gold_lost, p_run_bosses_defeated,
            p_run_xp_earned, p_run_level_at_end, p_run_duration_secs
        );
    END IF;

    RETURN QUERY SELECT true, 'Profile saved.'::TEXT;

EXCEPTION
    WHEN OTHERS THEN
        RETURN QUERY SELECT false, SQLERRM::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_upsert_profile IS
    'Atomic upsert of dungeon profile (with skills + faction) + run log. Advisory-locked per discord_id. Bot-only.';

REVOKE ALL ON FUNCTION discordsh.service_upsert_profile(
    BIGINT, TEXT, SMALLINT, SMALLINT, INT, INT, INT,
    INT, INT, INT, INT, INT, INT, INT,
    TEXT, TEXT, JSONB, TEXT[], JSONB, JSONB,
    SMALLINT, INT, INT, INT, INT, INT, INT, SMALLINT, INT
) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_upsert_profile(
    BIGINT, TEXT, SMALLINT, SMALLINT, INT, INT, INT,
    INT, INT, INT, INT, INT, INT, INT,
    TEXT, TEXT, JSONB, TEXT[], JSONB, JSONB,
    SMALLINT, INT, INT, INT, INT, INT, INT, SMALLINT, INT
) TO service_role;
ALTER FUNCTION discordsh.service_upsert_profile(
    BIGINT, TEXT, SMALLINT, SMALLINT, INT, INT, INT,
    INT, INT, INT, INT, INT, INT, INT,
    TEXT, TEXT, JSONB, TEXT[], JSONB, JSONB,
    SMALLINT, INT, INT, INT, INT, INT, INT, SMALLINT, INT
) OWNER TO service_role;

-- ===========================================
-- SERVICE FUNCTION: Leaderboard
--
-- Returns top N players by category.
-- Categories map to LeaderboardCategory proto enum:
--   1=xp (level,xp), 2=kills, 3=bosses, 4=rooms, 5=gold
--
-- Per-category queries for proper index utilization.
-- Deterministic tie-breakers via discord_id ASC.
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.service_leaderboard(
    p_category  SMALLINT,
    p_limit     INT DEFAULT 10
)
RETURNS TABLE(
    rank        BIGINT,
    discord_id  BIGINT,
    discord_name TEXT,
    level       SMALLINT,
    value       BIGINT
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    -- Reject invalid categories
    IF p_category NOT BETWEEN 1 AND 5 THEN
        RAISE EXCEPTION 'Invalid leaderboard category: %', p_category
            USING ERRCODE = '22023';
    END IF;

    -- Clamp limit to 1-50
    IF p_limit < 1 THEN p_limit := 1; END IF;
    IF p_limit > 50 THEN p_limit := 50; END IF;

    -- Per-category queries for index-friendly execution plans
    IF p_category = 1 THEN
        RETURN QUERY
        SELECT
            ROW_NUMBER() OVER (ORDER BY p.level DESC, p.xp DESC, p.discord_id ASC) AS rank,
            p.discord_id,
            p.discord_name,
            p.level,
            p.xp::BIGINT AS value
        FROM discordsh.dungeon_profiles p
        ORDER BY p.level DESC, p.xp DESC, p.discord_id ASC
        LIMIT p_limit;

    ELSIF p_category = 2 THEN
        RETURN QUERY
        SELECT
            ROW_NUMBER() OVER (ORDER BY p.lifetime_kills DESC, p.discord_id ASC) AS rank,
            p.discord_id,
            p.discord_name,
            p.level,
            p.lifetime_kills::BIGINT AS value
        FROM discordsh.dungeon_profiles p
        ORDER BY p.lifetime_kills DESC, p.discord_id ASC
        LIMIT p_limit;

    ELSIF p_category = 3 THEN
        RETURN QUERY
        SELECT
            ROW_NUMBER() OVER (ORDER BY p.lifetime_bosses_defeated DESC, p.discord_id ASC) AS rank,
            p.discord_id,
            p.discord_name,
            p.level,
            p.lifetime_bosses_defeated::BIGINT AS value
        FROM discordsh.dungeon_profiles p
        ORDER BY p.lifetime_bosses_defeated DESC, p.discord_id ASC
        LIMIT p_limit;

    ELSIF p_category = 4 THEN
        RETURN QUERY
        SELECT
            ROW_NUMBER() OVER (ORDER BY p.lifetime_rooms_cleared DESC, p.discord_id ASC) AS rank,
            p.discord_id,
            p.discord_name,
            p.level,
            p.lifetime_rooms_cleared::BIGINT AS value
        FROM discordsh.dungeon_profiles p
        ORDER BY p.lifetime_rooms_cleared DESC, p.discord_id ASC
        LIMIT p_limit;

    ELSIF p_category = 5 THEN
        RETURN QUERY
        SELECT
            ROW_NUMBER() OVER (ORDER BY p.lifetime_gold_earned DESC, p.discord_id ASC) AS rank,
            p.discord_id,
            p.discord_name,
            p.level,
            p.lifetime_gold_earned::BIGINT AS value
        FROM discordsh.dungeon_profiles p
        ORDER BY p.lifetime_gold_earned DESC, p.discord_id ASC
        LIMIT p_limit;
    END IF;
END;
$$;

COMMENT ON FUNCTION discordsh.service_leaderboard IS
    'Top N players by category: 1=xp, 2=kills, 3=bosses, 4=rooms, 5=gold. Index-friendly per-category queries. Bot-only.';

REVOKE ALL ON FUNCTION discordsh.service_leaderboard(SMALLINT, INT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_leaderboard(SMALLINT, INT) TO service_role;
ALTER FUNCTION discordsh.service_leaderboard(SMALLINT, INT) OWNER TO service_role;

-- ===========================================
-- SERVICE FUNCTION: Permadeath profile delete
--
-- Wipes a Discord user's dungeon profile when their character dies in
-- the Downed-state grace window. dungeon_runs rows for this Discord ID
-- are also removed via the existing ON DELETE CASCADE foreign key on
-- dungeon_runs.discord_id — full erasure, matching the "1 character per
-- Discord user, perma-dead = never existed" design contract.
--
-- Schema-qualifies pg_catalog.pg_advisory_xact_lock because the function
-- runs as SECURITY DEFINER with search_path = ''.
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.service_delete_profile(
    p_discord_id BIGINT
)
RETURNS BIGINT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_deleted BIGINT;
BEGIN
    IF p_discord_id IS NULL THEN
        RAISE EXCEPTION 'discord_id cannot be null'
            USING ERRCODE = '22004';
    END IF;

    PERFORM pg_catalog.pg_advisory_xact_lock(p_discord_id);

    DELETE FROM discordsh.dungeon_profiles
    WHERE discord_id = p_discord_id;

    GET DIAGNOSTICS v_deleted = ROW_COUNT;

    RETURN v_deleted;
END;
$$;

COMMENT ON FUNCTION discordsh.service_delete_profile(BIGINT) IS
    'Permadeath wipe — deletes one dungeon profile by Discord snowflake. Returns row count: 1 if deleted, 0 if absent. dungeon_runs rows for this Discord ID are also removed via the dungeon_runs.discord_id ON DELETE CASCADE foreign key (full erasure, by design).';

REVOKE ALL ON FUNCTION discordsh.service_delete_profile(BIGINT) FROM PUBLIC;
REVOKE ALL ON FUNCTION discordsh.service_delete_profile(BIGINT) FROM anon;
REVOKE ALL ON FUNCTION discordsh.service_delete_profile(BIGINT) FROM authenticated;

GRANT EXECUTE ON FUNCTION discordsh.service_delete_profile(BIGINT) TO service_role;

ALTER FUNCTION discordsh.service_delete_profile(BIGINT) OWNER TO service_role;

-- ===========================================
-- SERVICE FUNCTION: Load profile by Supabase auth UUID
--
-- Used by the isometric game to load a profile via JWT.
-- Returns empty if no profile is linked (guest mode).
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.service_load_profile_by_auth(
    p_auth_user_id UUID
)
RETURNS TABLE(
    discord_id BIGINT,
    discord_name TEXT,
    class_id SMALLINT,
    level SMALLINT,
    xp INT,
    xp_to_next INT,
    gold INT,
    lifetime_kills INT,
    lifetime_gold_earned INT,
    lifetime_rooms_cleared INT,
    lifetime_bosses_defeated INT,
    lifetime_deaths INT,
    lifetime_victories INT,
    lifetime_escapes INT,
    weapon TEXT,
    armor_gear TEXT,
    inventory JSONB,
    completed_quests TEXT[],
    skills JSONB,
    faction_standing JSONB,
    auth_user_id UUID,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    RETURN QUERY
    SELECT
        p.discord_id,
        p.discord_name,
        p.class_id,
        p.level,
        p.xp,
        p.xp_to_next,
        p.gold,
        p.lifetime_kills,
        p.lifetime_gold_earned,
        p.lifetime_rooms_cleared,
        p.lifetime_bosses_defeated,
        p.lifetime_deaths,
        p.lifetime_victories,
        p.lifetime_escapes,
        p.weapon,
        p.armor_gear,
        p.inventory,
        p.completed_quests,
        p.skills,
        p.faction_standing,
        p.auth_user_id,
        p.created_at,
        p.updated_at
    FROM discordsh.dungeon_profiles p
    WHERE p.auth_user_id = p_auth_user_id;
END;
$$;

COMMENT ON FUNCTION discordsh.service_load_profile_by_auth IS
    'Load a dungeon profile by Supabase auth UUID. Returns empty if no linked profile (guest mode).';

REVOKE ALL ON FUNCTION discordsh.service_load_profile_by_auth(UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_load_profile_by_auth(UUID) TO service_role;
ALTER FUNCTION discordsh.service_load_profile_by_auth(UUID) OWNER TO service_role;

-- ===========================================
-- SERVICE FUNCTION: Link Supabase auth account to Discord profile
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.service_link_auth(
    p_discord_id    BIGINT,
    p_auth_user_id  UUID
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    UPDATE discordsh.dungeon_profiles
    SET auth_user_id = p_auth_user_id
    WHERE discord_id = p_discord_id;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 'Discord profile not found.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY SELECT true, 'Account linked.'::TEXT;

EXCEPTION
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, 'Auth account already linked to another profile.'::TEXT;
    WHEN OTHERS THEN
        RETURN QUERY SELECT false, SQLERRM::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_link_auth IS
    'Link a Supabase auth.users UUID to a Discord dungeon profile. Enables cross-platform persistence.';

REVOKE ALL ON FUNCTION discordsh.service_link_auth(BIGINT, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_link_auth(BIGINT, UUID) TO service_role;
ALTER FUNCTION discordsh.service_link_auth(BIGINT, UUID) OWNER TO service_role;

-- ===========================================
-- MODE LOCK: prevents simultaneous Discord + isometric play
--
-- The same player should never have a Discord dungeon session AND an
-- isometric game session running at the same time — both writes to the
-- same profile would race and clobber each other (gold, inventory, skills).
--
-- service_claim_mode atomically claims the lock for one mode at a time.
-- service_release_mode releases the lock when the session ends.
-- Stale claims auto-expire after 30 minutes (covers crash recovery).
-- ===========================================

CREATE OR REPLACE FUNCTION discordsh.service_claim_mode(
    p_discord_id  BIGINT,
    p_mode        TEXT,
    p_session_id  TEXT,
    p_force       BOOLEAN DEFAULT FALSE
)
RETURNS TABLE(success BOOLEAN, current_mode TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_existing_mode       TEXT;
    v_existing_session_id TEXT;
    v_existing_started_at TIMESTAMPTZ;
    v_lock_age_minutes    NUMERIC;
    v_ttl_minutes         CONSTANT INT := 30;
BEGIN
    -- Validate mode value
    IF p_mode NOT IN ('discord', 'isometric') THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid mode (must be discord or isometric).'::TEXT;
        RETURN;
    END IF;

    IF p_session_id IS NULL OR p_session_id = '' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'session_id is required.'::TEXT;
        RETURN;
    END IF;

    -- Serialize per-player to avoid concurrent claims racing
    PERFORM pg_advisory_xact_lock(p_discord_id);

    SELECT active_mode, active_mode_session_id, active_mode_started_at
      INTO v_existing_mode, v_existing_session_id, v_existing_started_at
      FROM discordsh.dungeon_profiles
     WHERE discord_id = p_discord_id;

    -- Profile doesn't exist yet — auto-create with the claim
    IF NOT FOUND THEN
        INSERT INTO discordsh.dungeon_profiles (
            discord_id, discord_name, active_mode, active_mode_session_id, active_mode_started_at
        )
        VALUES (
            p_discord_id, 'Adventurer'::TEXT, p_mode, p_session_id, NOW()
        );
        RETURN QUERY SELECT true, p_mode, 'Mode claimed (new profile).'::TEXT;
        RETURN;
    END IF;

    -- No active claim → grant immediately
    IF v_existing_mode IS NULL THEN
        UPDATE discordsh.dungeon_profiles
           SET active_mode = p_mode,
               active_mode_session_id = p_session_id,
               active_mode_started_at = NOW()
         WHERE discord_id = p_discord_id;
        RETURN QUERY SELECT true, p_mode, 'Mode claimed.'::TEXT;
        RETURN;
    END IF;

    -- Same mode + same session = idempotent re-claim (refresh timestamp)
    IF v_existing_mode = p_mode AND v_existing_session_id = p_session_id THEN
        UPDATE discordsh.dungeon_profiles
           SET active_mode_started_at = NOW()
         WHERE discord_id = p_discord_id;
        RETURN QUERY SELECT true, p_mode, 'Mode reclaimed (refreshed).'::TEXT;
        RETURN;
    END IF;

    -- Different claim exists — check if it's stale
    v_lock_age_minutes := EXTRACT(EPOCH FROM (NOW() - v_existing_started_at)) / 60;

    IF v_lock_age_minutes > v_ttl_minutes OR p_force THEN
        -- Stale or forced override
        UPDATE discordsh.dungeon_profiles
           SET active_mode = p_mode,
               active_mode_session_id = p_session_id,
               active_mode_started_at = NOW()
         WHERE discord_id = p_discord_id;
        RETURN QUERY SELECT
            true,
            p_mode,
            FORMAT('Mode claimed (overrode stale %s claim, age %s min).',
                   v_existing_mode, ROUND(v_lock_age_minutes, 1))::TEXT;
        RETURN;
    END IF;

    -- Lock held by another active session — reject
    RETURN QUERY SELECT
        false,
        v_existing_mode,
        FORMAT('Player is already in %s (claim age %s min). Finish that session first.',
               v_existing_mode, ROUND(v_lock_age_minutes, 1))::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_claim_mode IS
    'Atomically claim the play mode lock for a player. Prevents simultaneous '
    'Discord + isometric sessions. Stale claims (>30min) auto-override.';

REVOKE ALL ON FUNCTION discordsh.service_claim_mode(BIGINT, TEXT, TEXT, BOOLEAN)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_claim_mode(BIGINT, TEXT, TEXT, BOOLEAN)
    TO service_role;
ALTER FUNCTION discordsh.service_claim_mode(BIGINT, TEXT, TEXT, BOOLEAN)
    OWNER TO service_role;

CREATE OR REPLACE FUNCTION discordsh.service_release_mode(
    p_discord_id BIGINT,
    p_session_id TEXT
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_existing_session_id TEXT;
BEGIN
    PERFORM pg_advisory_xact_lock(p_discord_id);

    SELECT active_mode_session_id INTO v_existing_session_id
      FROM discordsh.dungeon_profiles
     WHERE discord_id = p_discord_id;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 'Profile not found.'::TEXT;
        RETURN;
    END IF;

    IF v_existing_session_id IS NULL THEN
        RETURN QUERY SELECT true, 'No active claim.'::TEXT;
        RETURN;
    END IF;

    IF v_existing_session_id <> p_session_id THEN
        RETURN QUERY SELECT false, 'Lock owned by another session.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.dungeon_profiles
       SET active_mode = NULL,
           active_mode_session_id = NULL,
           active_mode_started_at = NULL
     WHERE discord_id = p_discord_id;

    RETURN QUERY SELECT true, 'Mode released.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_release_mode IS
    'Release the play mode lock if the caller still owns the session.';

REVOKE ALL ON FUNCTION discordsh.service_release_mode(BIGINT, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_release_mode(BIGINT, TEXT)
    TO service_role;
ALTER FUNCTION discordsh.service_release_mode(BIGINT, TEXT)
    OWNER TO service_role;

-- ===========================================
-- VERIFICATION
-- ===========================================

DO $$
BEGIN
    PERFORM set_config('search_path', '', true);

    -- Verify tables exist
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.tables
        WHERE table_schema = 'discordsh' AND table_name = 'dungeon_profiles'
    ) THEN
        RAISE EXCEPTION 'discordsh.dungeon_profiles table creation failed';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM information_schema.tables
        WHERE table_schema = 'discordsh' AND table_name = 'dungeon_runs'
    ) THEN
        RAISE EXCEPTION 'discordsh.dungeon_runs table creation failed';
    END IF;

    -- Verify service functions exist
    PERFORM 'discordsh.service_load_profile(bigint)'::regprocedure;
    PERFORM 'discordsh.service_upsert_profile(bigint, text, smallint, smallint, int, int, int, int, int, int, int, int, int, int, text, text, jsonb, text[], jsonb, jsonb, smallint, int, int, int, int, int, int, smallint, int)'::regprocedure;
    PERFORM 'discordsh.service_leaderboard(smallint, int)'::regprocedure;
    PERFORM 'discordsh.service_delete_profile(bigint)'::regprocedure;
    PERFORM 'discordsh.service_load_profile_by_auth(uuid)'::regprocedure;
    PERFORM 'discordsh.service_link_auth(bigint, uuid)'::regprocedure;
    PERFORM 'discordsh.service_claim_mode(bigint, text, text, boolean)'::regprocedure;
    PERFORM 'discordsh.service_release_mode(bigint, text)'::regprocedure;

    -- Verify cross-platform columns exist
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'discordsh' AND table_name = 'dungeon_profiles' AND column_name = 'skills'
    ) THEN
        RAISE EXCEPTION 'skills column missing on discordsh.dungeon_profiles';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'discordsh' AND table_name = 'dungeon_profiles' AND column_name = 'faction_standing'
    ) THEN
        RAISE EXCEPTION 'faction_standing column missing on discordsh.dungeon_profiles';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'discordsh' AND table_name = 'dungeon_profiles' AND column_name = 'active_mode'
    ) THEN
        RAISE EXCEPTION 'active_mode column missing on discordsh.dungeon_profiles';
    END IF;

    -- Verify validation function exists
    PERFORM 'discordsh.is_valid_inventory(jsonb)'::regprocedure;

    -- Verify trigger functions exist
    PERFORM 'discordsh.trg_dungeon_profiles_updated_at()'::regprocedure;
    PERFORM 'discordsh.trg_dungeon_profiles_protect_timestamps()'::regprocedure;
    PERFORM 'discordsh.trg_dungeon_runs_protect_ended_at()'::regprocedure;
    PERFORM 'discordsh.trg_dungeon_runs_append_only()'::regprocedure;

    -- Verify anon CANNOT access dungeon tables
    IF has_table_privilege('anon', 'discordsh.dungeon_profiles', 'SELECT') THEN
        RAISE EXCEPTION 'anon must NOT have SELECT on discordsh.dungeon_profiles';
    END IF;

    IF has_table_privilege('anon', 'discordsh.dungeon_runs', 'SELECT') THEN
        RAISE EXCEPTION 'anon must NOT have SELECT on discordsh.dungeon_runs';
    END IF;

    -- Verify authenticated CANNOT access dungeon tables
    IF has_table_privilege('authenticated', 'discordsh.dungeon_profiles', 'SELECT') THEN
        RAISE EXCEPTION 'authenticated must NOT have SELECT on discordsh.dungeon_profiles';
    END IF;

    IF has_table_privilege('authenticated', 'discordsh.dungeon_runs', 'SELECT') THEN
        RAISE EXCEPTION 'authenticated must NOT have SELECT on discordsh.dungeon_runs';
    END IF;

    -- Verify anon/authenticated CANNOT execute service functions
    IF has_function_privilege('anon', 'discordsh.service_load_profile(bigint)', 'EXECUTE') THEN
        RAISE EXCEPTION 'anon must NOT have execute on discordsh.service_load_profile';
    END IF;

    IF has_function_privilege('authenticated', 'discordsh.service_load_profile(bigint)', 'EXECUTE') THEN
        RAISE EXCEPTION 'authenticated must NOT have execute on discordsh.service_load_profile';
    END IF;

    IF has_function_privilege('anon', 'discordsh.service_leaderboard(smallint, int)', 'EXECUTE') THEN
        RAISE EXCEPTION 'anon must NOT have execute on discordsh.service_leaderboard';
    END IF;

    IF has_function_privilege('authenticated', 'discordsh.service_leaderboard(smallint, int)', 'EXECUTE') THEN
        RAISE EXCEPTION 'authenticated must NOT have execute on discordsh.service_leaderboard';
    END IF;

    IF has_function_privilege('anon', 'discordsh.service_delete_profile(bigint)', 'EXECUTE') THEN
        RAISE EXCEPTION 'anon must NOT have execute on discordsh.service_delete_profile';
    END IF;

    IF has_function_privilege('authenticated', 'discordsh.service_delete_profile(bigint)', 'EXECUTE') THEN
        RAISE EXCEPTION 'authenticated must NOT have execute on discordsh.service_delete_profile';
    END IF;

    -- Verify ownership of all functions
    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.trg_dungeon_profiles_updated_at()'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.trg_dungeon_profiles_updated_at must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.trg_dungeon_profiles_protect_timestamps()'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.trg_dungeon_profiles_protect_timestamps must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.trg_dungeon_runs_protect_ended_at()'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.trg_dungeon_runs_protect_ended_at must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.trg_dungeon_runs_append_only()'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.trg_dungeon_runs_append_only must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.service_upsert_profile(bigint, text, smallint, smallint, int, int, int, int, int, int, int, int, int, int, text, text, jsonb, text[], jsonb, jsonb, smallint, int, int, int, int, int, int, smallint, int)'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.service_upsert_profile must be owned by service_role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'discordsh.service_leaderboard(smallint, int)'::regprocedure
          AND pg_get_userbyid(proowner) <> 'service_role'
    ) THEN
        RAISE EXCEPTION 'discordsh.service_leaderboard must be owned by service_role';
    END IF;

    RAISE NOTICE 'discordsh_dungeon_profiles.sql: tables, indexes, triggers, service functions verified successfully.';
END;
$$ LANGUAGE plpgsql;

COMMIT;

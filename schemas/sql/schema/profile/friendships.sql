-- ===========================================
-- PROFILE: FRIENDSHIPS AND BLOCKS
--
-- One consent graph for every product. Mail asks it whether A may write to
-- B; a game asks it whether A may invite B. Two consumers asking the same
-- question of two different tables is how the answers drift apart.
--
-- Friendship is symmetric and stored as ONE canonical row per pair, ordered
-- low_user_id < high_user_id. Mirrored two-row designs drift, and drift here
-- means one side's client says friends while the other's says not.
--
-- Blocking is NOT symmetric and lives in its own table. Folding it in as a
-- third state would make A blocking B overwrite the shared row, losing who
-- blocked whom and resurrecting the friendship on unblock.
-- ===========================================

CREATE TABLE IF NOT EXISTS profile.friendships (
    low_user_id  uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    high_user_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    state        text NOT NULL DEFAULT 'pending',
    requested_by uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    created_at   timestamptz NOT NULL DEFAULT now(),
    responded_at timestamptz,

    PRIMARY KEY (low_user_id, high_user_id),

    CONSTRAINT friendships_state_chk
        CHECK (state IN ('pending', 'accepted')),

    -- The ordering is the table's identity, not a caller convention.
    CONSTRAINT friendships_ordered_chk
        CHECK (low_user_id < high_user_id),

    -- A request must come from one of the two parties.
    CONSTRAINT friendships_requester_chk
        CHECK (requested_by IN (low_user_id, high_user_id)),

    -- An accepted row without a response time, or a pending row with one,
    -- means some path set state without going through accept.
    CONSTRAINT friendships_responded_chk
        CHECK ((state = 'pending'  AND responded_at IS NULL)
            OR (state = 'accepted' AND responded_at IS NOT NULL))
);

-- The PK serves lookups by low_user_id; the reverse direction needs its own.
CREATE INDEX IF NOT EXISTS friendships_high_idx
    ON profile.friendships (high_user_id, low_user_id);

CREATE INDEX IF NOT EXISTS friendships_pending_idx
    ON profile.friendships (requested_by, created_at DESC)
 WHERE state = 'pending';

CREATE TABLE IF NOT EXISTS profile.blocks (
    blocker_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    blocked_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),

    PRIMARY KEY (blocker_id, blocked_id),

    CONSTRAINT blocks_no_self_chk CHECK (blocker_id <> blocked_id)
);

-- "who blocked me" is asked on every permission check.
CREATE INDEX IF NOT EXISTS blocks_blocked_idx
    ON profile.blocks (blocked_id, blocker_id);

-- The tables are owned by postgres because every service_* function is, and
-- a definer function has only the privileges of its owner.
ALTER TABLE profile.friendships OWNER TO postgres;
ALTER TABLE profile.blocks      OWNER TO postgres;

ALTER TABLE profile.friendships ENABLE ROW LEVEL SECURITY;
ALTER TABLE profile.blocks      ENABLE ROW LEVEL SECURITY;

-- Not FORCE: the owner is the definer path itself, and forcing it would mean
-- writing INSERT/UPDATE/DELETE policies, which is precisely the rule
-- duplication this design avoids. Clients are held out by grants instead --
-- they have SELECT and nothing else, so the pair ordering, the block rules
-- and the rate limit cannot be bypassed by writing the table directly.
-- authenticated held no USAGE on this schema, so the proxy surface and the
-- policies below were both unreachable -- granted here rather than assumed.
-- Safe to open: no function in profile carries a PUBLIC execute grant and
-- profile.username grants authenticated nothing, so this exposes only the two
-- tables created above, both of which are under RLS.
GRANT USAGE ON SCHEMA profile TO authenticated;

REVOKE ALL ON TABLE profile.friendships FROM PUBLIC, anon, authenticated;
REVOKE ALL ON TABLE profile.blocks      FROM PUBLIC, anon, authenticated;
GRANT SELECT ON TABLE profile.friendships TO authenticated;
GRANT SELECT ON TABLE profile.blocks      TO authenticated;

-- profile is exposed through PostgREST, so these policies are the boundary,
-- not a second line behind one. Reads only: every write goes through a
-- proxy_ function so the ordering, the rate limit and the block rules cannot
-- be bypassed by writing the table directly.
-- A policy's own subqueries are subject to RLS too, so reading profile.blocks
-- inline here would be filtered by blocks_owner_read -- which exposes only
-- rows the caller wrote. "Did someone block me" is exactly the question that
-- policy hides, so the inline check silently matched nothing and was dead
-- code. A definer predicate is the only way to ask it without also handing
-- the caller the ability to enumerate who blocked them.
CREATE OR REPLACE FUNCTION profile.is_blocked_by(
    p_blocked_id uuid,
    p_blocker_id uuid
)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT EXISTS (
        SELECT 1
          FROM profile.blocks AS bl
         WHERE bl.blocker_id = p_blocker_id
           AND bl.blocked_id = p_blocked_id
    );
$$;

ALTER FUNCTION profile.is_blocked_by(uuid, uuid) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile.is_blocked_by(uuid, uuid) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION profile.is_blocked_by(uuid, uuid) TO service_role;

-- The policy runs as the reader, so the reader needs EXECUTE on its helper.
-- In profile, which PostgREST serves, that made it an RPC answering "did A
-- block B" for any pair; profile_rls is not served.
CREATE SCHEMA IF NOT EXISTS profile_rls;
REVOKE ALL ON SCHEMA profile_rls FROM PUBLIC;
GRANT USAGE ON SCHEMA profile_rls TO authenticated, service_role;

CREATE OR REPLACE FUNCTION profile_rls.is_blocked_by(
    p_blocked_id uuid,
    p_blocker_id uuid
)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT EXISTS (
        SELECT 1
          FROM profile.blocks AS bl
         WHERE bl.blocker_id = p_blocker_id
           AND bl.blocked_id = p_blocked_id
    );
$$;

ALTER FUNCTION profile_rls.is_blocked_by(uuid, uuid) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile_rls.is_blocked_by(uuid, uuid) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile_rls.is_blocked_by(uuid, uuid) TO authenticated, service_role;

CREATE POLICY friendships_participant_read ON profile.friendships
    FOR SELECT TO authenticated
    USING (
        (SELECT auth.uid()) IN (low_user_id, high_user_id)
        AND NOT profile_rls.is_blocked_by(
            (SELECT auth.uid()),
            CASE WHEN low_user_id = (SELECT auth.uid())
                 THEN high_user_id ELSE low_user_id END)
    );

-- You can see who you blocked. You can never see who blocked you: that would
-- turn blocking into a notification to the person being blocked.
CREATE POLICY blocks_owner_read ON profile.blocks
    FOR SELECT TO authenticated
    USING (blocker_id = (SELECT auth.uid()));

COMMENT ON TABLE profile.friendships IS
    'Symmetric consent graph, one canonical row per pair (low_user_id < high_user_id). Accepted friendship is permission to contact across every product.';
COMMENT ON TABLE profile.blocks IS
    'Asymmetric blocks. Overrides friendship everywhere. Never readable by the blocked party.';

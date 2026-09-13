-- migrate:up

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
        CHECK (requested_by IN (low_user_id, high_user_id))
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
REVOKE ALL ON TABLE profile.friendships FROM PUBLIC, anon, authenticated;
REVOKE ALL ON TABLE profile.blocks      FROM PUBLIC, anon, authenticated;
GRANT SELECT ON TABLE profile.friendships TO authenticated;
GRANT SELECT ON TABLE profile.blocks      TO authenticated;

-- profile is exposed through PostgREST, so these policies are the boundary,
-- not a second line behind one. Reads only: every write goes through a
-- proxy_ function so the ordering, the rate limit and the block rules cannot
-- be bypassed by writing the table directly.
CREATE POLICY friendships_participant_read ON profile.friendships
    FOR SELECT TO authenticated
    USING (
        (SELECT auth.uid()) IN (low_user_id, high_user_id)
        AND NOT EXISTS (
            SELECT 1 FROM profile.blocks AS b
             WHERE b.blocked_id = (SELECT auth.uid())
               AND b.blocker_id = CASE
                   WHEN low_user_id = (SELECT auth.uid()) THEN high_user_id
                   ELSE low_user_id END
        )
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

-- ===========================================
-- PROFILE: FRIENDSHIP RPC SURFACE
--
-- service_* take an explicit user id and are service_role only: mail, game
-- servers, bots. proxy_* take no user id at all -- they derive it from
-- auth.uid() -- and are what a browser or game client calls. A client that
-- cannot name a user id cannot act as one.
-- ===========================================

CREATE OR REPLACE FUNCTION profile.pending_request_cap()
RETURNS integer
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$ SELECT 100; $$;

-- The one question every product asks. Accepted friendship, and no block in
-- either direction -- a block outranks a friendship rather than deleting the
-- answer, so a consumer that forgets to check blocks separately still gets
-- the right answer from here.
CREATE OR REPLACE FUNCTION profile.may_contact(p_a uuid, p_b uuid)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT EXISTS (
        SELECT 1
          FROM profile.friendships AS f
         WHERE f.low_user_id  = least(p_a, p_b)
           AND f.high_user_id = greatest(p_a, p_b)
           AND f.state = 'accepted'
    )
    AND NOT EXISTS (
        SELECT 1
          FROM profile.blocks AS bl
         WHERE (bl.blocker_id = p_a AND bl.blocked_id = p_b)
            OR (bl.blocker_id = p_b AND bl.blocked_id = p_a)
    )
    AND p_a IS NOT NULL AND p_b IS NOT NULL AND p_a <> p_b;
$$;

CREATE OR REPLACE FUNCTION profile.service_friend_request(
    p_user_id   uuid,
    p_target_id uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_low     uuid := least(p_user_id, p_target_id);
    v_high    uuid := greatest(p_user_id, p_target_id);
    v_row     profile.friendships;
    v_pending integer;
BEGIN
    IF p_user_id IS NULL OR p_target_id IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'missing_user');
    END IF;
    IF p_user_id = p_target_id THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'self');
    END IF;

    -- A blocked requester is told the same thing an ignored one is told, and
    -- nothing is written. Any other answer tells them they were blocked.
    IF EXISTS (
        SELECT 1 FROM profile.blocks AS bl
         WHERE (bl.blocker_id = p_target_id AND bl.blocked_id = p_user_id)
            OR (bl.blocker_id = p_user_id AND bl.blocked_id = p_target_id)
    ) THEN
        RETURN jsonb_build_object('ok', true, 'state', 'pending');
    END IF;

    PERFORM pg_advisory_xact_lock(
        hashtextextended('profile.friendship:' || p_user_id::text, 0));

    SELECT * INTO v_row
      FROM profile.friendships AS f
     WHERE f.low_user_id = v_low AND f.high_user_id = v_high;

    IF FOUND THEN
        IF v_row.state = 'accepted' THEN
            RETURN jsonb_build_object('ok', true, 'state', 'accepted');
        END IF;
        -- Both sides asked, so the consent is already mutual.
        IF v_row.requested_by <> p_user_id THEN
            UPDATE profile.friendships
               SET state = 'accepted', responded_at = now()
             WHERE low_user_id = v_low AND high_user_id = v_high;
            RETURN jsonb_build_object('ok', true, 'state', 'accepted');
        END IF;
        RETURN jsonb_build_object('ok', true, 'state', 'pending');
    END IF;

    SELECT count(*) INTO v_pending
      FROM profile.friendships AS f
     WHERE f.requested_by = p_user_id AND f.state = 'pending';
    IF v_pending >= profile.pending_request_cap() THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'too_many_pending');
    END IF;

    INSERT INTO profile.friendships (low_user_id, high_user_id, state, requested_by)
    VALUES (v_low, v_high, 'pending', p_user_id);

    RETURN jsonb_build_object('ok', true, 'state', 'pending');
END;
$$;

CREATE OR REPLACE FUNCTION profile.service_friend_respond(
    p_user_id uuid,
    p_peer_id uuid,
    p_accept  boolean
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_low  uuid := least(p_user_id, p_peer_id);
    v_high uuid := greatest(p_user_id, p_peer_id);
    v_row  profile.friendships;
BEGIN
    IF p_user_id IS NULL OR p_peer_id IS NULL OR p_user_id = p_peer_id THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_request');
    END IF;

    SELECT * INTO v_row
      FROM profile.friendships AS f
     WHERE f.low_user_id = v_low AND f.high_user_id = v_high
       FOR UPDATE;

    IF NOT FOUND OR v_row.state <> 'pending' THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_pending_request');
    END IF;

    -- Only the party who did NOT ask can answer.
    IF v_row.requested_by = p_user_id THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'not_yours_to_answer');
    END IF;

    IF p_accept THEN
        UPDATE profile.friendships
           SET state = 'accepted', responded_at = now()
         WHERE low_user_id = v_low AND high_user_id = v_high;
        RETURN jsonb_build_object('ok', true, 'state', 'accepted');
    END IF;

    DELETE FROM profile.friendships
     WHERE low_user_id = v_low AND high_user_id = v_high;
    RETURN jsonb_build_object('ok', true, 'state', 'declined');
END;
$$;

CREATE OR REPLACE FUNCTION profile.service_friend_remove(
    p_user_id uuid,
    p_peer_id uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    DELETE FROM profile.friendships
     WHERE low_user_id = least(p_user_id, p_peer_id)
       AND high_user_id = greatest(p_user_id, p_peer_id);
    RETURN jsonb_build_object('ok', true, 'state', 'none');
END;
$$;

CREATE OR REPLACE FUNCTION profile.service_block(
    p_user_id   uuid,
    p_target_id uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF p_user_id IS NULL OR p_target_id IS NULL OR p_user_id = p_target_id THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_request');
    END IF;

    INSERT INTO profile.blocks (blocker_id, blocked_id)
    VALUES (p_user_id, p_target_id)
    ON CONFLICT DO NOTHING;

    -- Blocking ends the friendship rather than shadowing it, so an unblock
    -- does not silently restore contact that was never re-consented to.
    DELETE FROM profile.friendships
     WHERE low_user_id = least(p_user_id, p_target_id)
       AND high_user_id = greatest(p_user_id, p_target_id);

    RETURN jsonb_build_object('ok', true);
END;
$$;

CREATE OR REPLACE FUNCTION profile.service_unblock(
    p_user_id   uuid,
    p_target_id uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    DELETE FROM profile.blocks
     WHERE blocker_id = p_user_id AND blocked_id = p_target_id;
    RETURN jsonb_build_object('ok', true);
END;
$$;

CREATE OR REPLACE FUNCTION profile.service_friend_list(p_user_id uuid)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT coalesce(jsonb_agg(jsonb_build_object(
               'user_id',      peer,
               'username',     u.username,
               'state',        f.state,
               'requested_by', f.requested_by,
               'incoming',     f.state = 'pending' AND f.requested_by <> p_user_id,
               'created_at',   f.created_at
           ) ORDER BY f.created_at DESC), '[]'::jsonb)
      FROM profile.friendships AS f
      CROSS JOIN LATERAL (
          SELECT CASE WHEN f.low_user_id = p_user_id
                      THEN f.high_user_id ELSE f.low_user_id END
      ) AS p(peer)
      LEFT JOIN profile.username AS u ON u.user_id = p.peer
     WHERE p_user_id IS NOT NULL
       AND p_user_id IN (f.low_user_id, f.high_user_id)
       -- A block hides the pair from the blocked party in both directions.
       AND NOT EXISTS (
           SELECT 1 FROM profile.blocks AS bl
            WHERE bl.blocked_id = p_user_id AND bl.blocker_id = p.peer
       );
$$;

-- ===========================================
-- PROXY SURFACE: auth.uid() only, entered by $username
-- ===========================================

CREATE OR REPLACE FUNCTION profile.proxy_friend_request(p_username text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me     uuid := auth.uid();
    v_target uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_target := profile.get_id_by_username(p_username);
    IF v_target IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_friend_request(v_me, v_target);
END;
$$;

CREATE OR REPLACE FUNCTION profile.proxy_friend_respond(
    p_username text,
    p_accept   boolean
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me   uuid := auth.uid();
    v_peer uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_peer := profile.get_id_by_username(p_username);
    IF v_peer IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_friend_respond(v_me, v_peer, coalesce(p_accept, false));
END;
$$;

CREATE OR REPLACE FUNCTION profile.proxy_friend_remove(p_username text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me   uuid := auth.uid();
    v_peer uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_peer := profile.get_id_by_username(p_username);
    IF v_peer IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_friend_remove(v_me, v_peer);
END;
$$;

CREATE OR REPLACE FUNCTION profile.proxy_block(p_username text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me     uuid := auth.uid();
    v_target uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_target := profile.get_id_by_username(p_username);
    IF v_target IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_block(v_me, v_target);
END;
$$;

CREATE OR REPLACE FUNCTION profile.proxy_unblock(p_username text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me     uuid := auth.uid();
    v_target uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_target := profile.get_id_by_username(p_username);
    IF v_target IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_unblock(v_me, v_target);
END;
$$;

CREATE OR REPLACE FUNCTION profile.proxy_friend_list()
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me uuid := auth.uid();
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    RETURN profile.service_friend_list(v_me);
END;
$$;

-- ===========================================
-- OWNERSHIP AND GRANTS
--
-- Every function here is owned by postgres. profile.proxy_add_username is
-- owned by service_role, and mixing owners is what let a definer function
-- lose access to its own helpers once PUBLIC was revoked.
-- ===========================================

ALTER FUNCTION profile.pending_request_cap()                       OWNER TO postgres;
ALTER FUNCTION profile.may_contact(uuid, uuid)                     OWNER TO postgres;
ALTER FUNCTION profile.service_friend_request(uuid, uuid)          OWNER TO postgres;
ALTER FUNCTION profile.service_friend_respond(uuid, uuid, boolean) OWNER TO postgres;
ALTER FUNCTION profile.service_friend_remove(uuid, uuid)           OWNER TO postgres;
ALTER FUNCTION profile.service_block(uuid, uuid)                   OWNER TO postgres;
ALTER FUNCTION profile.service_unblock(uuid, uuid)                 OWNER TO postgres;
ALTER FUNCTION profile.service_friend_list(uuid)                   OWNER TO postgres;
ALTER FUNCTION profile.proxy_friend_request(text)                  OWNER TO postgres;
ALTER FUNCTION profile.proxy_friend_respond(text, boolean)         OWNER TO postgres;
ALTER FUNCTION profile.proxy_friend_remove(text)                   OWNER TO postgres;
ALTER FUNCTION profile.proxy_block(text)                           OWNER TO postgres;
ALTER FUNCTION profile.proxy_unblock(text)                         OWNER TO postgres;
ALTER FUNCTION profile.proxy_friend_list()                         OWNER TO postgres;

REVOKE ALL ON FUNCTION profile.pending_request_cap()                       FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.may_contact(uuid, uuid)                     FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_friend_request(uuid, uuid)          FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_friend_respond(uuid, uuid, boolean) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_friend_remove(uuid, uuid)           FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_block(uuid, uuid)                   FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_unblock(uuid, uuid)                 FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_friend_list(uuid)                   FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.proxy_friend_request(text)                  FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_friend_respond(text, boolean)         FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_friend_remove(text)                   FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_block(text)                           FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_unblock(text)                         FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_friend_list()                         FROM PUBLIC, anon;

-- service_* answer for any user id, so only trusted backends may call them.
GRANT EXECUTE ON FUNCTION profile.may_contact(uuid, uuid)                     TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_friend_request(uuid, uuid)          TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_friend_respond(uuid, uuid, boolean) TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_friend_remove(uuid, uuid)           TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_block(uuid, uuid)                   TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_unblock(uuid, uuid)                 TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_friend_list(uuid)                   TO service_role;

GRANT EXECUTE ON FUNCTION profile.proxy_friend_request(text)          TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_friend_respond(text, boolean) TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_friend_remove(text)           TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_block(text)                   TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_unblock(text)                 TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_friend_list()                 TO authenticated, service_role;

-- migrate:down

DROP FUNCTION IF EXISTS profile.proxy_friend_list();
DROP FUNCTION IF EXISTS profile.proxy_unblock(text);
DROP FUNCTION IF EXISTS profile.proxy_block(text);
DROP FUNCTION IF EXISTS profile.proxy_friend_remove(text);
DROP FUNCTION IF EXISTS profile.proxy_friend_respond(text, boolean);
DROP FUNCTION IF EXISTS profile.proxy_friend_request(text);
DROP FUNCTION IF EXISTS profile.service_friend_list(uuid);
DROP FUNCTION IF EXISTS profile.service_unblock(uuid, uuid);
DROP FUNCTION IF EXISTS profile.service_block(uuid, uuid);
DROP FUNCTION IF EXISTS profile.service_friend_remove(uuid, uuid);
DROP FUNCTION IF EXISTS profile.service_friend_respond(uuid, uuid, boolean);
DROP FUNCTION IF EXISTS profile.service_friend_request(uuid, uuid);
DROP FUNCTION IF EXISTS profile.may_contact(uuid, uuid);
DROP FUNCTION IF EXISTS profile.pending_request_cap();

-- friendships' read policy references profile.blocks, so it goes first.
DROP TABLE IF EXISTS profile.friendships;
DROP TABLE IF EXISTS profile.blocks;

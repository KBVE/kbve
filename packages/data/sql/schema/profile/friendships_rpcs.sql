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

-- Every operation on a pair takes THIS lock, derived from the canonical
-- ordering so both parties compute the same key. Locking on the caller
-- instead lets crossed requests -- A asking B while B asks A -- pass each
-- other's existence check and collide on the primary key, and lets a block
-- interleave with a request so the friendship outlives the block.
CREATE OR REPLACE FUNCTION profile.pair_lock_key(p_a uuid, p_b uuid)
RETURNS bigint
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT pg_catalog.hashtextextended(
        'profile.friendship:' || least(p_a, p_b)::text
                              || ':' || greatest(p_a, p_b)::text, 0);
$$;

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

    PERFORM pg_advisory_xact_lock(profile.pair_lock_key(p_user_id, p_target_id));

    -- Re-checked under the lock: a block committed between the check above
    -- and here would otherwise leave a friendship standing behind it.
    IF EXISTS (
        SELECT 1 FROM profile.blocks AS bl
         WHERE (bl.blocker_id = p_target_id AND bl.blocked_id = p_user_id)
            OR (bl.blocker_id = p_user_id AND bl.blocked_id = p_target_id)
    ) THEN
        RETURN jsonb_build_object('ok', true, 'state', 'pending');
    END IF;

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
    -- NULL would otherwise fall through IF and read as a decline.
    IF p_accept IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_request');
    END IF;

    PERFORM pg_advisory_xact_lock(profile.pair_lock_key(p_user_id, p_peer_id));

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
    IF p_user_id IS NULL OR p_peer_id IS NULL OR p_user_id = p_peer_id THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_request');
    END IF;

    PERFORM pg_advisory_xact_lock(profile.pair_lock_key(p_user_id, p_peer_id));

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

    PERFORM pg_advisory_xact_lock(profile.pair_lock_key(p_user_id, p_target_id));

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
    IF p_user_id IS NULL OR p_target_id IS NULL OR p_user_id = p_target_id THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_request');
    END IF;

    PERFORM pg_advisory_xact_lock(profile.pair_lock_key(p_user_id, p_target_id));

    DELETE FROM profile.blocks
     WHERE blocker_id = p_user_id AND blocked_id = p_target_id;
    RETURN jsonb_build_object('ok', true);
END;
$$;

-- The pending cap bounds outgoing requests, not accepted friends or incoming
-- ones, so an established account's list is unbounded. Keyset paginated on
-- (created_at, peer) -- peer breaks ties, since equal timestamps under a
-- plain offset silently skip rows.
CREATE OR REPLACE FUNCTION profile.service_friend_list(
    p_user_id   uuid,
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT coalesce(jsonb_agg(jsonb_build_object(
               'user_id',      t.peer,
               'username',     t.username,
               'state',        t.state,
               'requested_by', t.requested_by,
               'incoming',     t.state = 'pending' AND t.requested_by <> p_user_id,
               'created_at',   t.created_at
           ) ORDER BY t.created_at DESC, t.peer DESC), '[]'::jsonb)
      FROM (
          SELECT p.peer, u.username, f.state, f.requested_by, f.created_at
            FROM profile.friendships AS f
            CROSS JOIN LATERAL (
                SELECT CASE WHEN f.low_user_id = p_user_id
                            THEN f.high_user_id ELSE f.low_user_id END
            ) AS p(peer)
            LEFT JOIN profile.username AS u ON u.user_id = p.peer
           WHERE p_user_id IS NOT NULL
             AND p_user_id IN (f.low_user_id, f.high_user_id)
             -- A block hides the pair from the blocked party in both directions.
             AND NOT profile.is_blocked_by(p_user_id, p.peer)
             AND ((p_before IS NULL OR p_before_id IS NULL)
                  OR (f.created_at, p.peer) < (p_before, p_before_id))
           ORDER BY f.created_at DESC, p.peer DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 100)
      ) AS t;
$$;

-- ===========================================
-- PROXY SURFACE: auth.uid() only, entered by $username
-- ===========================================

-- Username resolution used by the proxy surface. profile.get_id_by_username
-- is in this mirror and in production but in no migration, so a database
-- built from migrations alone does not have it; this resolves against the
-- username table's own CHECKs rather than depending on something that is
-- not really there.
CREATE OR REPLACE FUNCTION profile.user_id_for_username(p_username text)
RETURNS uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT u.user_id
      FROM profile.username AS u
     WHERE u.username = lower(btrim(coalesce(p_username, '')))
     LIMIT 1;
$$;

ALTER FUNCTION profile.user_id_for_username(text) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile.user_id_for_username(text) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile.user_id_for_username(text) TO authenticated, service_role;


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
    v_target := profile.user_id_for_username(p_username);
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
    v_peer := profile.user_id_for_username(p_username);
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
    v_peer := profile.user_id_for_username(p_username);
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
    v_target := profile.user_id_for_username(p_username);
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
    v_target := profile.user_id_for_username(p_username);
    IF v_target IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_unblock(v_me, v_target);
END;
$$;

CREATE OR REPLACE FUNCTION profile.proxy_friend_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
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
    RETURN profile.service_friend_list(v_me, p_limit, p_before, p_before_id);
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
ALTER FUNCTION profile.pair_lock_key(uuid, uuid)                   OWNER TO postgres;
ALTER FUNCTION profile.may_contact(uuid, uuid)                     OWNER TO postgres;
ALTER FUNCTION profile.service_friend_request(uuid, uuid)          OWNER TO postgres;
ALTER FUNCTION profile.service_friend_respond(uuid, uuid, boolean) OWNER TO postgres;
ALTER FUNCTION profile.service_friend_remove(uuid, uuid)           OWNER TO postgres;
ALTER FUNCTION profile.service_block(uuid, uuid)                   OWNER TO postgres;
ALTER FUNCTION profile.service_unblock(uuid, uuid)                 OWNER TO postgres;
ALTER FUNCTION profile.service_friend_list(uuid, integer, timestamptz, uuid) OWNER TO postgres;
ALTER FUNCTION profile.proxy_friend_request(text)                  OWNER TO postgres;
ALTER FUNCTION profile.proxy_friend_respond(text, boolean)         OWNER TO postgres;
ALTER FUNCTION profile.proxy_friend_remove(text)                   OWNER TO postgres;
ALTER FUNCTION profile.proxy_block(text)                           OWNER TO postgres;
ALTER FUNCTION profile.proxy_unblock(text)                         OWNER TO postgres;
ALTER FUNCTION profile.proxy_friend_list(integer, timestamptz, uuid)        OWNER TO postgres;

REVOKE ALL ON FUNCTION profile.pending_request_cap()                       FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.pair_lock_key(uuid, uuid)                   FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.may_contact(uuid, uuid)                     FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_friend_request(uuid, uuid)          FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_friend_respond(uuid, uuid, boolean) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_friend_remove(uuid, uuid)           FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_block(uuid, uuid)                   FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_unblock(uuid, uuid)                 FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.service_friend_list(uuid, integer, timestamptz, uuid) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.proxy_friend_request(text)                  FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_friend_respond(text, boolean)         FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_friend_remove(text)                   FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_block(text)                           FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_unblock(text)                         FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION profile.proxy_friend_list(integer, timestamptz, uuid)        FROM PUBLIC, anon;

-- service_* answer for any user id, so only trusted backends may call them.
GRANT EXECUTE ON FUNCTION profile.may_contact(uuid, uuid)                     TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_friend_request(uuid, uuid)          TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_friend_respond(uuid, uuid, boolean) TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_friend_remove(uuid, uuid)           TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_block(uuid, uuid)                   TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_unblock(uuid, uuid)                 TO service_role;
GRANT EXECUTE ON FUNCTION profile.service_friend_list(uuid, integer, timestamptz, uuid) TO service_role;

GRANT EXECUTE ON FUNCTION profile.proxy_friend_request(text)          TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_friend_respond(text, boolean) TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_friend_remove(text)           TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_block(text)                   TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_unblock(text)                 TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION profile.proxy_friend_list(integer, timestamptz, uuid) TO authenticated, service_role;

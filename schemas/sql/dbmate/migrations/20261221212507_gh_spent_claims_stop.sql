-- migrate:up

-- An event whose worker keeps dying dead-letters, and a Discord message is
-- claimed for posting once (#136 item 14).
CREATE OR REPLACE FUNCTION gh.claim_undelivered_events(
    p_limit       INT      DEFAULT 50,
    p_lease_secs  INT      DEFAULT 300
)
RETURNS TABLE (
    id                BIGINT,
    owner             TEXT,
    repo              TEXT,
    number            INT,
    event_type        TEXT,
    actor             TEXT,
    payload           JSONB,
    created_at        TIMESTAMPTZ,
    delivery_attempts INT,
    claim_token       UUID
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
ROWS 50
COST 100
AS $$
DECLARE
    v_lease INTERVAL := make_interval(secs => GREATEST(p_lease_secs, 30));
BEGIN
    -- A worker that dies on an event never calls mark_event_failed, so its
    -- attempts run out here. 25 is that function's default p_max_attempts.
    UPDATE gh.issue_event e
        SET delivery_state = 3,
            claimed_at     = NULL,
            claim_token    = NULL,
            last_error     = LEFT('lease expired on attempt ' || e.delivery_attempts
                                  || COALESCE('; ' || e.last_error, ''), 2000),
            updated_at     = now()
        FROM (
            SELECT x.id
            FROM gh.issue_event x
            WHERE x.delivery_state = 1
              AND x.claimed_at < now() - v_lease
              AND x.delivery_attempts >= 25
            FOR UPDATE SKIP LOCKED
        ) spent
        WHERE e.id = spent.id;

    RETURN QUERY
    WITH claimable AS (
        SELECT inner_e.id
        FROM gh.issue_event inner_e
        WHERE inner_e.delivery_state = 0
           OR (
               inner_e.delivery_state = 1
               AND inner_e.claimed_at < now() - v_lease
           )
        ORDER BY inner_e.created_at ASC
        LIMIT LEAST(GREATEST(p_limit, 1), 250)
        FOR UPDATE SKIP LOCKED
    )
    UPDATE gh.issue_event e
        SET delivery_state    = 1,
            claimed_at        = now(),
            claim_token       = gen_random_uuid(),
            delivery_attempts = e.delivery_attempts + 1,
            updated_at        = now()
        FROM claimable c
        WHERE e.id = c.id
        RETURNING
            e.id, e.owner, e.repo, e.number, e.event_type, e.actor,
            e.payload, e.created_at, e.delivery_attempts, e.claim_token;
END;
$$;

ALTER FUNCTION gh.claim_undelivered_events(INT, INT) OWNER TO service_role;
REVOKE ALL ON FUNCTION gh.claim_undelivered_events(INT, INT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION gh.claim_undelivered_events(INT, INT)
    TO service_role;

COMMENT ON FUNCTION gh.claim_undelivered_events(INT, INT) IS
'Lease-based claim. Returns events that are either unclaimed (state=0) or whose claim has expired (state=1 AND claimed_at < now() - p_lease_secs). Sets state=1, claimed_at=now(), generates a fresh claim_token (UUID), increments delivery_attempts. Does NOT mark delivered — caller must invoke mark_event_delivered with the returned claim_token after Discord succeeds, or mark_event_failed on failure. claim_token is required by the finalizers so a stalled worker cannot finalize a row that another worker has since reclaimed. A claim that expires on its 25th attempt or later goes to dead_letter (state=3) instead of being returned again.';

CREATE OR REPLACE FUNCTION gh.claim_comment_mirror(
    p_discord_message_id BIGINT,
    p_discord_channel_id BIGINT,
    p_owner              TEXT,
    p_repo               TEXT,
    p_number             INT,
    p_direction          TEXT,
    p_author             TEXT,
    p_lease_secs         INT DEFAULT 300
)
RETURNS BOOLEAN
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    WITH ins AS (
        INSERT INTO gh.comment_mirror (
            discord_message_id, discord_channel_id, github_comment_id,
            owner, repo, number, direction, author, claim_expires_at
        )
        VALUES (
            p_discord_message_id, p_discord_channel_id, NULL,
            p_owner, p_repo, p_number, p_direction, p_author,
            statement_timestamp()
                + make_interval(secs => LEAST(GREATEST(COALESCE(p_lease_secs, 300), 1), 3600))
        )
        ON CONFLICT (discord_message_id) DO NOTHING
        RETURNING TRUE
    )
    SELECT EXISTS (SELECT FROM ins);
$$;

ALTER FUNCTION gh.claim_comment_mirror(BIGINT, BIGINT, TEXT, TEXT, INT, TEXT, TEXT, INT) OWNER TO service_role;
REVOKE ALL ON FUNCTION gh.claim_comment_mirror(BIGINT, BIGINT, TEXT, TEXT, INT, TEXT, TEXT, INT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION gh.claim_comment_mirror(BIGINT, BIGINT, TEXT, TEXT, INT, TEXT, TEXT, INT)
    TO service_role;

COMMENT ON FUNCTION gh.claim_comment_mirror(BIGINT, BIGINT, TEXT, TEXT, INT, TEXT, TEXT, INT) IS
'Idempotency claim for reverse sync. Inserts a placeholder mirror row (github_comment_id NULL) and returns TRUE when the caller now owns posting the GitHub comment; FALSE on every later call for that message, so a redelivery never posts twice. An unfinalized row does not prove the post failed, so it is never handed out again: claim_expires_at (now + lease, clamped 1..3600s) only marks when the claim can be read as abandoned.';

-- migrate:down

CREATE OR REPLACE FUNCTION gh.claim_undelivered_events(
    p_limit       INT      DEFAULT 50,
    p_lease_secs  INT      DEFAULT 300
)
RETURNS TABLE (
    id                BIGINT,
    owner             TEXT,
    repo              TEXT,
    number            INT,
    event_type        TEXT,
    actor             TEXT,
    payload           JSONB,
    created_at        TIMESTAMPTZ,
    delivery_attempts INT,
    claim_token       UUID
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
ROWS 50
COST 100
AS $$
DECLARE
    v_lease INTERVAL := make_interval(secs => GREATEST(p_lease_secs, 30));
BEGIN
    RETURN QUERY
    WITH claimable AS (
        SELECT inner_e.id
        FROM gh.issue_event inner_e
        WHERE inner_e.delivery_state = 0
           OR (
               inner_e.delivery_state = 1
               AND inner_e.claimed_at < now() - v_lease
           )
        ORDER BY inner_e.created_at ASC
        LIMIT LEAST(GREATEST(p_limit, 1), 250)
        FOR UPDATE SKIP LOCKED
    )
    UPDATE gh.issue_event e
        SET delivery_state    = 1,
            claimed_at        = now(),
            claim_token       = gen_random_uuid(),
            delivery_attempts = e.delivery_attempts + 1,
            updated_at        = now()
        FROM claimable c
        WHERE e.id = c.id
        RETURNING
            e.id, e.owner, e.repo, e.number, e.event_type, e.actor,
            e.payload, e.created_at, e.delivery_attempts, e.claim_token;
END;
$$;

ALTER FUNCTION gh.claim_undelivered_events(INT, INT) OWNER TO service_role;
REVOKE ALL ON FUNCTION gh.claim_undelivered_events(INT, INT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION gh.claim_undelivered_events(INT, INT)
    TO service_role;

COMMENT ON FUNCTION gh.claim_undelivered_events(INT, INT) IS
'Lease-based claim. Returns events that are either unclaimed (state=0) or whose claim has expired (state=1 AND claimed_at < now() - p_lease_secs). Sets state=1, claimed_at=now(), generates a fresh claim_token (UUID), increments delivery_attempts. Does NOT mark delivered — caller must invoke mark_event_delivered with the returned claim_token after Discord succeeds, or mark_event_failed on failure. claim_token is required by the finalizers so a stalled worker cannot finalize a row that another worker has since reclaimed.';

CREATE OR REPLACE FUNCTION gh.claim_comment_mirror(
    p_discord_message_id BIGINT,
    p_discord_channel_id BIGINT,
    p_owner              TEXT,
    p_repo               TEXT,
    p_number             INT,
    p_direction          TEXT,
    p_author             TEXT,
    p_lease_secs         INT DEFAULT 300
)
RETURNS BOOLEAN
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    WITH ins AS (
        INSERT INTO gh.comment_mirror (
            discord_message_id, discord_channel_id, github_comment_id,
            owner, repo, number, direction, author, claim_expires_at
        )
        VALUES (
            p_discord_message_id, p_discord_channel_id, NULL,
            p_owner, p_repo, p_number, p_direction, p_author,
            statement_timestamp()
                + make_interval(secs => LEAST(GREATEST(COALESCE(p_lease_secs, 300), 1), 3600))
        )
        ON CONFLICT (discord_message_id) DO UPDATE
            SET claim_expires_at = EXCLUDED.claim_expires_at,
                updated_at       = statement_timestamp()
            WHERE gh.comment_mirror.github_comment_id IS NULL
              AND gh.comment_mirror.deleted_at IS NULL
              AND COALESCE(gh.comment_mirror.claim_expires_at, '-infinity'::timestamptz)
                  <= statement_timestamp()
        RETURNING TRUE
    )
    SELECT EXISTS (SELECT FROM ins);
$$;

ALTER FUNCTION gh.claim_comment_mirror(BIGINT, BIGINT, TEXT, TEXT, INT, TEXT, TEXT, INT) OWNER TO service_role;
REVOKE ALL ON FUNCTION gh.claim_comment_mirror(BIGINT, BIGINT, TEXT, TEXT, INT, TEXT, TEXT, INT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION gh.claim_comment_mirror(BIGINT, BIGINT, TEXT, TEXT, INT, TEXT, TEXT, INT)
    TO service_role;

COMMENT ON FUNCTION gh.claim_comment_mirror(BIGINT, BIGINT, TEXT, TEXT, INT, TEXT, TEXT, INT) IS
'Lease-based idempotency claim for reverse sync. Inserts a placeholder mirror row (github_comment_id NULL, claim_expires_at = statement_timestamp()+lease, lease clamped 1..3600s) and returns TRUE when the caller now owns posting the GitHub comment. On a duplicate delivery it re-claims (TRUE) only if the row is still unfinalized AND the prior lease has expired — so concurrent/rapid redeliveries do NOT each fire a GitHub POST, while a genuinely failed post can retry after the lease lapses. Returns FALSE once github_comment_id is set, so a replayed message_create posts exactly one comment.';

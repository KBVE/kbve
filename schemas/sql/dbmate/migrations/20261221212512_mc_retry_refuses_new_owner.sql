-- migrate:up

-- A failed build is retried only while the player who queued it still owns the
-- lot (#136 item 13).
CREATE OR REPLACE FUNCTION mc.service_retry_failed_build(p_build_id text, p_reset_attempts boolean DEFAULT false)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_lot_id              TEXT;
    v_action_kind         SMALLINT;
    v_schematic_id        TEXT;
    v_schematic_id_before TEXT;
    v_lot_current_schem   TEXT;
    v_actor               UUID;
    v_lot_owner           UUID;
    v_rowcount            INTEGER;
BEGIN
    IF p_build_id IS NULL OR btrim(p_build_id) = '' THEN
        RAISE EXCEPTION 'build_id cannot be empty' USING ERRCODE = '22004';
    END IF;

    -- apply_state = 2 (failed) only — cancelled (4) is terminal by
    -- admin action and cannot be retried without re-queueing through
    -- the normal RPC.
    SELECT lot_id, action_kind, schematic_id, schematic_id_before, actor_user_id
      INTO v_lot_id, v_action_kind, v_schematic_id, v_schematic_id_before, v_actor
      FROM mc.lot_build_log
     WHERE build_id = p_build_id
       AND apply_state = 2
     FOR UPDATE;

    IF NOT FOUND THEN
        RETURN FALSE;
    END IF;

    -- Invariant checks: build needs a schematic, demolish doesn't.
    IF v_action_kind = 0 AND v_schematic_id IS NULL THEN
        RAISE EXCEPTION 'build job % is malformed: missing schematic', p_build_id
            USING ERRCODE = '22023';
    END IF;
    IF v_action_kind = 1 AND v_schematic_id IS NOT NULL THEN
        RAISE EXCEPTION 'demolish job % is malformed: schematic must be NULL', p_build_id
            USING ERRCODE = '22023';
    END IF;

    -- Lock the lot row so concurrent queue-build / queue-demolish /
    -- release flows serialize against this retry. They already take
    -- FOR UPDATE on the same row.
    SELECT current_schematic_id, owner_user_id INTO v_lot_current_schem, v_lot_owner
      FROM mc.lot WHERE lot_id = v_lot_id
      FOR UPDATE;

    IF v_lot_owner IS DISTINCT FROM v_actor THEN
        RAISE EXCEPTION 'lot % changed hands since job % queued; cannot retry',
            v_lot_id, p_build_id USING ERRCODE = '42501';
    END IF;

    -- Pre-empt the partial unique index (apply_state IN (0,3)) with an
    -- explicit guard so callers see a clean error, not a 23505 from a
    -- late constraint violation.
    IF EXISTS (
        SELECT 1
          FROM mc.lot_build_log b
         WHERE b.lot_id = v_lot_id
           AND b.apply_state IN (0, 3)
           AND b.build_id <> p_build_id
    ) THEN
        RAISE EXCEPTION 'lot % already has an active queued/claimed job', v_lot_id
            USING ERRCODE = '23505';
    END IF;

    -- Schematic-drift check covers both directions: NULL → set, set →
    -- NULL, and set → different. Skipping the NULL case let an
    -- intermediate successful build between queue and retry slip
    -- through (snapshot=NULL, current_schematic=set).
    IF v_lot_current_schem IS DISTINCT FROM v_schematic_id_before THEN
        RAISE EXCEPTION 'lot % current_schematic changed since job % queued; cannot retry',
            v_lot_id, p_build_id USING ERRCODE = '22023';
    END IF;

    IF v_action_kind = 0 THEN
        UPDATE mc.lot
           SET state = 3
         WHERE lot_id = v_lot_id
           AND state IN (1, 2);
    ELSE
        UPDATE mc.lot
           SET state = 4
         WHERE lot_id = v_lot_id
           AND state = 2;
    END IF;

    GET DIAGNOSTICS v_rowcount = ROW_COUNT;
    IF v_rowcount <> 1 THEN
        RAISE EXCEPTION 'lot % is not in a retryable state for build %', v_lot_id, p_build_id
            USING ERRCODE = '22023';
    END IF;

    UPDATE mc.lot_build_log
       SET apply_state     = 0,
           apply_error     = NULL,
           failed_at       = NULL,
           applied_at      = NULL,
           claimed_at      = NULL,
           claimed_by      = NULL,
           attempt_count   = CASE WHEN p_reset_attempts THEN 0
                                   ELSE attempt_count END,
           last_attempt_at = NULL
     WHERE build_id = p_build_id
       AND apply_state = 2;

    RETURN TRUE;
END;
$function$;

-- migrate:down

CREATE OR REPLACE FUNCTION mc.service_retry_failed_build(p_build_id text, p_reset_attempts boolean DEFAULT false)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_lot_id              TEXT;
    v_action_kind         SMALLINT;
    v_schematic_id        TEXT;
    v_schematic_id_before TEXT;
    v_lot_current_schem   TEXT;
    v_rowcount            INTEGER;
BEGIN
    IF p_build_id IS NULL OR btrim(p_build_id) = '' THEN
        RAISE EXCEPTION 'build_id cannot be empty' USING ERRCODE = '22004';
    END IF;

    -- apply_state = 2 (failed) only — cancelled (4) is terminal by
    -- admin action and cannot be retried without re-queueing through
    -- the normal RPC.
    SELECT lot_id, action_kind, schematic_id, schematic_id_before
      INTO v_lot_id, v_action_kind, v_schematic_id, v_schematic_id_before
      FROM mc.lot_build_log
     WHERE build_id = p_build_id
       AND apply_state = 2
     FOR UPDATE;

    IF NOT FOUND THEN
        RETURN FALSE;
    END IF;

    -- Invariant checks: build needs a schematic, demolish doesn't.
    IF v_action_kind = 0 AND v_schematic_id IS NULL THEN
        RAISE EXCEPTION 'build job % is malformed: missing schematic', p_build_id
            USING ERRCODE = '22023';
    END IF;
    IF v_action_kind = 1 AND v_schematic_id IS NOT NULL THEN
        RAISE EXCEPTION 'demolish job % is malformed: schematic must be NULL', p_build_id
            USING ERRCODE = '22023';
    END IF;

    -- Lock the lot row so concurrent queue-build / queue-demolish /
    -- release flows serialize against this retry. They already take
    -- FOR UPDATE on the same row.
    SELECT current_schematic_id INTO v_lot_current_schem
      FROM mc.lot WHERE lot_id = v_lot_id
      FOR UPDATE;

    -- Pre-empt the partial unique index (apply_state IN (0,3)) with an
    -- explicit guard so callers see a clean error, not a 23505 from a
    -- late constraint violation.
    IF EXISTS (
        SELECT 1
          FROM mc.lot_build_log b
         WHERE b.lot_id = v_lot_id
           AND b.apply_state IN (0, 3)
           AND b.build_id <> p_build_id
    ) THEN
        RAISE EXCEPTION 'lot % already has an active queued/claimed job', v_lot_id
            USING ERRCODE = '23505';
    END IF;

    -- Schematic-drift check covers both directions: NULL → set, set →
    -- NULL, and set → different. Skipping the NULL case let an
    -- intermediate successful build between queue and retry slip
    -- through (snapshot=NULL, current_schematic=set).
    IF v_lot_current_schem IS DISTINCT FROM v_schematic_id_before THEN
        RAISE EXCEPTION 'lot % current_schematic changed since job % queued; cannot retry',
            v_lot_id, p_build_id USING ERRCODE = '22023';
    END IF;

    IF v_action_kind = 0 THEN
        UPDATE mc.lot
           SET state = 3
         WHERE lot_id = v_lot_id
           AND state IN (1, 2);
    ELSE
        UPDATE mc.lot
           SET state = 4
         WHERE lot_id = v_lot_id
           AND state = 2;
    END IF;

    GET DIAGNOSTICS v_rowcount = ROW_COUNT;
    IF v_rowcount <> 1 THEN
        RAISE EXCEPTION 'lot % is not in a retryable state for build %', v_lot_id, p_build_id
            USING ERRCODE = '22023';
    END IF;

    UPDATE mc.lot_build_log
       SET apply_state     = 0,
           apply_error     = NULL,
           failed_at       = NULL,
           applied_at      = NULL,
           claimed_at      = NULL,
           claimed_by      = NULL,
           attempt_count   = CASE WHEN p_reset_attempts THEN 0
                                   ELSE attempt_count END,
           last_attempt_at = NULL
     WHERE build_id = p_build_id
       AND apply_state = 2;

    RETURN TRUE;
END;
$function$;

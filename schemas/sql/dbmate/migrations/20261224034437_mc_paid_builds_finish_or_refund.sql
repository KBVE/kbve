-- migrate:up

-- A paid lot build is picked up, and one that cannot finish is refunded (#550).
-- A claim whose worker goes silent is tried again, up to 5 claims. A job its
-- worker reports as failed, that has used its claims, or that is cancelled is
-- refunded once, and a refunded job is never tried again.
-- Mirror: schemas/sql/schema/mc/mc_lot.sql and mc_lot_rpcs.sql.

ALTER TABLE mc.lot_build_log
    ADD COLUMN refunded_at              TIMESTAMPTZ,
    ADD COLUMN refund_credits_ledger_id BIGINT,
    ADD COLUMN refund_khash_ledger_id   BIGINT,
    ADD CONSTRAINT mc_lot_build_log_refund_chk CHECK (
        (refunded_at IS NULL
            AND refund_credits_ledger_id IS NULL
            AND refund_khash_ledger_id IS NULL)
        OR (refunded_at IS NOT NULL
            AND apply_state IN (2, 4)
            AND price_credits + price_khash > 0
            AND (price_credits > 0) = (refund_credits_ledger_id IS NOT NULL)
            AND (price_khash > 0) = (refund_khash_ledger_id IS NOT NULL))
    );
COMMENT ON COLUMN mc.lot_build_log.refunded_at IS
    'When the price was paid back. Only a failed or cancelled job has it, so a refunded job can never be queued again.';

-- build_id and lot_id were both an output column and a table column here.
CREATE OR REPLACE FUNCTION mc.service_claim_pending_builds(p_worker_id text, p_limit integer DEFAULT 32)
 RETURNS TABLE(build_id text, lot_id text, actor_user_id uuid, action_kind smallint, schematic_id text, queued_at timestamp with time zone, world text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, anchor_y smallint, resource_path text, dims_x smallint, dims_y smallint, dims_z smallint)
 LANGUAGE plpgsql
 SECURITY DEFINER ROWS 32
 SET search_path TO ''
AS $function$
BEGIN
    IF p_worker_id IS NULL OR btrim(p_worker_id) = '' THEN
        RAISE EXCEPTION 'worker_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF length(p_worker_id) > 128 THEN
        RAISE EXCEPTION 'worker_id too long (max 128)' USING ERRCODE = '22001';
    END IF;

    -- Final ORDER BY because UPDATE...RETURNING is unordered; workers
    -- process the batch in queued order. p_limit=0 is dry-poll.
    RETURN QUERY
    WITH picked AS (
        SELECT q.build_id
          FROM mc.lot_build_log q
         WHERE q.apply_state = 0
           AND q.attempt_count < 5
         ORDER BY q.queued_at, q.build_id
         LIMIT GREATEST(0, LEAST(COALESCE(p_limit, 32), 256))
         FOR NO KEY UPDATE SKIP LOCKED
    ),
    nowish AS (SELECT clock_timestamp() AS ts),
    claimed AS (
        UPDATE mc.lot_build_log b
           SET apply_state     = 3,
               claimed_at      = nowish.ts,
               claimed_by      = p_worker_id,
               attempt_count   = b.attempt_count + 1,
               last_attempt_at = nowish.ts
          FROM picked, nowish
         WHERE b.build_id = picked.build_id
        RETURNING b.build_id, b.lot_id, b.actor_user_id,
                  b.action_kind, b.schematic_id, b.queued_at
    )
    -- Denormalize lot + schematic so workers skip follow-up reads.
    SELECT c.build_id, c.lot_id, c.actor_user_id, c.action_kind::SMALLINT,
           c.schematic_id, c.queued_at,
           l.world, l.chunk_x_min, l.chunk_x_max,
           l.chunk_z_min, l.chunk_z_max,
           l.block_x_min, l.block_x_max,
           l.block_z_min, l.block_z_max, l.anchor_y,
           s.resource_path, s.dims_x, s.dims_y, s.dims_z
      FROM claimed c
      JOIN mc.lot l ON l.lot_id = c.lot_id
      LEFT JOIN mc.schematic s ON s.schematic_id = c.schematic_id
     ORDER BY c.queued_at, c.build_id;
END;
$function$;

CREATE OR REPLACE FUNCTION mc.service_repair_orphan_transitional(p_dry_run boolean DEFAULT true)
 RETURNS TABLE(lot_id text, prior_state smallint, new_state smallint, latest_build_id text, latest_apply_state smallint, latest_failed_at timestamp with time zone, latest_apply_error text)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    -- Candidates first; UPDATE RETURNING sees NEW only, so prior_state
    -- needs to be captured before the write.
    IF p_dry_run THEN
        RETURN QUERY
        SELECT c.lot_id,
               c.prior_state,
               c.new_state,
               c.latest_build_id,
               c.latest_apply_state,
               c.latest_failed_at,
               c.latest_apply_error
          FROM (
            SELECT l.lot_id,
                   l.state::SMALLINT AS prior_state,
                   (CASE WHEN l.current_schematic_id IS NULL THEN 1 ELSE 2 END)::SMALLINT AS new_state,
                   latest.build_id        AS latest_build_id,
                   latest.apply_state::SMALLINT AS latest_apply_state,
                   latest.failed_at       AS latest_failed_at,
                   latest.apply_error     AS latest_apply_error
              FROM mc.lot l
              LEFT JOIN mc.lot_build_log b
                ON b.lot_id = l.lot_id
               AND b.apply_state IN (0, 3)
              LEFT JOIN LATERAL (
                SELECT j.build_id, j.apply_state, j.failed_at, j.apply_error
                  FROM mc.lot_build_log j
                 WHERE j.lot_id = l.lot_id
                 ORDER BY j.queued_at DESC, j.build_id DESC
                 LIMIT 1
              ) latest ON TRUE
             WHERE l.state IN (3, 4)
               AND b.build_id IS NULL
          ) c;
    ELSE
        RETURN QUERY
        WITH candidates AS (
            SELECT l.lot_id,
                   l.state::SMALLINT AS prior_state,
                   (CASE WHEN l.current_schematic_id IS NULL THEN 1 ELSE 2 END)::SMALLINT AS new_state,
                   latest.build_id        AS latest_build_id,
                   latest.apply_state::SMALLINT AS latest_apply_state,
                   latest.failed_at       AS latest_failed_at,
                   latest.apply_error     AS latest_apply_error
              FROM mc.lot l
              LEFT JOIN mc.lot_build_log b
                ON b.lot_id = l.lot_id
               AND b.apply_state IN (0, 3)
              LEFT JOIN LATERAL (
                SELECT j.build_id, j.apply_state, j.failed_at, j.apply_error
                  FROM mc.lot_build_log j
                 WHERE j.lot_id = l.lot_id
                 ORDER BY j.queued_at DESC, j.build_id DESC
                 LIMIT 1
              ) latest ON TRUE
             WHERE l.state IN (3, 4)
               AND b.build_id IS NULL
        ),
        updated AS (
            UPDATE mc.lot l
               SET state = c.new_state
              FROM candidates c
             WHERE l.lot_id = c.lot_id
            RETURNING l.lot_id
        )
        SELECT c.lot_id, c.prior_state, c.new_state,
               c.latest_build_id, c.latest_apply_state,
               c.latest_failed_at, c.latest_apply_error
          FROM candidates c
          JOIN updated u ON u.lot_id = c.lot_id;
    END IF;
END;
$function$;

CREATE OR REPLACE FUNCTION mc._refund_build(p_build_id text)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_job     mc.lot_build_log%ROWTYPE;
    v_reason  TEXT;
    v_credits BIGINT;
    v_khash   BIGINT;
BEGIN
    SELECT * INTO v_job FROM mc.lot_build_log WHERE build_id = p_build_id FOR UPDATE;
    IF NOT FOUND OR v_job.refunded_at IS NOT NULL
       OR (v_job.price_credits = 0 AND v_job.price_khash = 0) THEN
        RETURN FALSE;
    END IF;
    IF v_job.apply_state NOT IN (2, 4) THEN
        RAISE EXCEPTION 'build % can still finish (apply_state=%); not refunded',
            p_build_id, v_job.apply_state USING ERRCODE = '22023';
    END IF;

    v_reason := 'mc.lot.build.refund:' || v_job.lot_id || ':' || v_job.schematic_id;
    IF v_job.price_credits > 0 THEN
        v_credits := wallet.service_credit(
            (SELECT e.account_id FROM wallet.ledger e WHERE e.id = v_job.wallet_credits_ledger_id),
            'credits'::wallet.currency_kind, v_job.price_credits,
            'refund'::wallet.source_kind, v_reason, 'mc.lot_build_log', NULL,
            mc._derive_idem_key(v_job.idempotency_key, 'refund:credits'));
    END IF;
    IF v_job.price_khash > 0 THEN
        v_khash := wallet.service_credit(
            (SELECT e.account_id FROM wallet.ledger e WHERE e.id = v_job.wallet_khash_ledger_id),
            'khash'::wallet.currency_kind, v_job.price_khash,
            'refund'::wallet.source_kind, v_reason, 'mc.lot_build_log', NULL,
            mc._derive_idem_key(v_job.idempotency_key, 'refund:khash'));
    END IF;

    UPDATE mc.lot_build_log
       SET refunded_at              = clock_timestamp(),
           refund_credits_ledger_id = v_credits,
           refund_khash_ledger_id   = v_khash
     WHERE build_id = p_build_id;
    RETURN TRUE;
END;
$function$;

ALTER FUNCTION mc._refund_build(p_build_id text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc._refund_build(p_build_id text) FROM PUBLIC, service_role;
COMMENT ON FUNCTION mc._refund_build(p_build_id text) IS
    'Pays a failed or cancelled job''s price back to the account that paid it, once. False when it was free or is already refunded.';

CREATE OR REPLACE FUNCTION mc._fail_build(p_build_id text, p_error text)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_job          mc.lot_build_log%ROWTYPE;
    v_lot_restored BOOLEAN;
BEGIN
    UPDATE mc.lot_build_log
       SET apply_state = 2,
           apply_error = left(p_error, 2048),
           failed_at = clock_timestamp(),
           applied_at = NULL,
           claimed_at = NULL,
           claimed_by = NULL
     WHERE build_id = p_build_id
       AND apply_state = 3
    RETURNING * INTO STRICT v_job;

    -- Rows queued before the snapshot columns existed fall back to the
    -- lot's own schematic.
    UPDATE mc.lot
       SET state = CASE
              WHEN v_job.lot_state_before IS NOT NULL THEN v_job.lot_state_before
              WHEN v_job.action_kind = 1 THEN 2
              WHEN current_schematic_id IS NULL THEN 1
              ELSE 2
           END,
           current_schematic_id = CASE
              WHEN v_job.lot_state_before IS NULL THEN current_schematic_id
              WHEN v_job.lot_state_before = 2 THEN v_job.schematic_id_before
              ELSE NULL
           END
     WHERE lot_id = v_job.lot_id
       AND state IN (3, 4);
    v_lot_restored := FOUND;

    PERFORM mc._refund_build(p_build_id);
    RETURN v_lot_restored;
END;
$function$;

ALTER FUNCTION mc._fail_build(p_build_id text, p_error text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc._fail_build(p_build_id text, p_error text) FROM PUBLIC, service_role;
COMMENT ON FUNCTION mc._fail_build(p_build_id text, p_error text) IS
    'Ends a claimed job as failed: the lot goes back to its state before the order and the price is refunded. False when the lot was not under build or demolition.';

CREATE OR REPLACE FUNCTION mc.service_mark_build_failed(p_build_id text, p_worker_id text, p_error text)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_lot_id TEXT;
BEGIN
    IF p_build_id IS NULL OR btrim(p_build_id) = '' THEN
        RAISE EXCEPTION 'build_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_worker_id IS NULL OR btrim(p_worker_id) = '' THEN
        RAISE EXCEPTION 'worker_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF length(p_worker_id) > 128 THEN
        RAISE EXCEPTION 'worker_id too long (max 128)' USING ERRCODE = '22001';
    END IF;

    SELECT lot_id INTO v_lot_id
      FROM mc.lot_build_log
     WHERE build_id = p_build_id
       AND apply_state = 3
       AND claimed_by = p_worker_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RETURN FALSE;
    END IF;

    IF NOT mc._fail_build(p_build_id,
                          COALESCE(NULLIF(btrim(p_error), ''), 'worker reported failure')) THEN
        RAISE EXCEPTION 'lot % not in active build/demolish state at failure ACK time', v_lot_id
            USING ERRCODE = '22023';
    END IF;

    RETURN TRUE;
END;
$function$;

CREATE OR REPLACE FUNCTION mc.service_requeue_stale_claims(p_older_than_seconds integer DEFAULT 300, p_limit integer DEFAULT 128)
 RETURNS TABLE(requeued_count integer, exhausted_count integer)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_job RECORD;
BEGIN
    requeued_count := 0;
    exhausted_count := 0;
    FOR v_job IN
        SELECT b.build_id, b.attempt_count
          FROM mc.lot_build_log b
         WHERE b.apply_state = 3
           AND b.claimed_at < clock_timestamp()
                            - make_interval(secs =>
                                LEAST(GREATEST(1, COALESCE(p_older_than_seconds, 300)), 86400))
         ORDER BY b.claimed_at, b.build_id
         LIMIT GREATEST(0, LEAST(COALESCE(p_limit, 128), 512))
         FOR NO KEY UPDATE SKIP LOCKED
    LOOP
        IF v_job.attempt_count < 5 THEN
            UPDATE mc.lot_build_log
               SET apply_state = 0,
                   claimed_at = NULL,
                   claimed_by = NULL
             WHERE build_id = v_job.build_id;
            requeued_count := requeued_count + 1;
        ELSE
            -- One job that cannot be refunded must not stop the others.
            BEGIN
                PERFORM mc._fail_build(v_job.build_id,
                                       'retry budget exhausted after stale claim recovery');
                exhausted_count := exhausted_count + 1;
            EXCEPTION WHEN OTHERS THEN
                RAISE WARNING 'build % not failed: % %', v_job.build_id, SQLSTATE, SQLERRM;
            END;
        END IF;
    END LOOP;
    RETURN NEXT;
END;
$function$;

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
    v_attempts            INTEGER;
    v_refunded_at         TIMESTAMPTZ;
    v_rowcount            INTEGER;
BEGIN
    IF p_build_id IS NULL OR btrim(p_build_id) = '' THEN
        RAISE EXCEPTION 'build_id cannot be empty' USING ERRCODE = '22004';
    END IF;

    -- apply_state = 2 (failed) only — cancelled (4) is terminal by
    -- admin action and cannot be retried without re-queueing through
    -- the normal RPC.
    SELECT lot_id, action_kind, schematic_id, schematic_id_before, actor_user_id,
           attempt_count, refunded_at
      INTO v_lot_id, v_action_kind, v_schematic_id, v_schematic_id_before, v_actor,
           v_attempts, v_refunded_at
      FROM mc.lot_build_log
     WHERE build_id = p_build_id
       AND apply_state = 2
     FOR UPDATE;

    IF NOT FOUND THEN
        RETURN FALSE;
    END IF;

    IF v_refunded_at IS NOT NULL THEN
        RAISE EXCEPTION 'build % was refunded; cannot retry, it has to be ordered again', p_build_id
            USING ERRCODE = '22023';
    END IF;
    -- service_claim_pending_builds never picks a job up at 5 attempts.
    IF v_attempts >= 5 AND p_reset_attempts IS NOT TRUE THEN
        RAISE EXCEPTION 'build % has used its attempts; cannot retry without p_reset_attempts', p_build_id
            USING ERRCODE = '22023';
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

CREATE OR REPLACE FUNCTION mc.service_release_user_lots(p_user_id uuid, p_force boolean DEFAULT false)
 RETURNS TABLE(lot_id text, prior_state smallint)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_build_id TEXT;
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null' USING ERRCODE = '22004';
    END IF;

    -- Job-driven guard: drifted system could have apply_state IN (0,3)
    -- rows even when no lot is in state (3,4). Check the build_log
    -- side directly so the guard is the source of truth.
    IF NOT p_force AND EXISTS (
        SELECT 1
          FROM mc.lot l
          JOIN mc.lot_build_log b ON b.lot_id = l.lot_id
         WHERE l.owner_user_id = p_user_id
           AND b.apply_state IN (0, 3)
    ) THEN
        RAISE EXCEPTION 'user % has active build jobs; pass p_force = TRUE to override',
            p_user_id USING ERRCODE = '22023';
    END IF;

    -- p_force: cancel any active build/demolish jobs first so worker
    -- ACKs against the now-vacant lots can't violate
    -- mc_lot_owner_state_chk or leave stuck claimed rows. Cancelled
    -- (4) is distinct from failed (2) so retry/listing/dashboards can
    -- tell the difference.
    IF p_force THEN
        FOR v_build_id IN
            UPDATE mc.lot_build_log b
               SET apply_state = 4,
                   apply_error = 'cancelled by forced user lot release',
                   failed_at = NULL,
                   claimed_at = NULL,
                   claimed_by = NULL
              FROM mc.lot l
             WHERE b.lot_id = l.lot_id
               AND l.owner_user_id = p_user_id
               AND b.apply_state IN (0, 3)
            RETURNING b.build_id
        LOOP
            PERFORM mc._refund_build(v_build_id);
        END LOOP;
    END IF;

    -- candidates CTE pins the prior state before the UPDATE so
    -- RETURNING can surface it (UPDATE...RETURNING reads NEW).
    RETURN QUERY
    WITH candidates AS (
        SELECT l.lot_id, l.state::SMALLINT AS prior_state
          FROM mc.lot l
         WHERE l.owner_user_id = p_user_id
    ),
    cleared AS (
        UPDATE mc.lot l
           SET state = 0,
               owner_user_id = NULL,
               current_schematic_id = NULL
          FROM candidates c
         WHERE l.lot_id = c.lot_id
        RETURNING l.lot_id, c.prior_state
    )
    SELECT cleared.lot_id, cleared.prior_state FROM cleared;
END;
$function$;

CREATE OR REPLACE FUNCTION public.proxy_list_my_builds(p_limit integer DEFAULT 20)
 RETURNS TABLE(build_id text, lot_id text, action_kind smallint, schematic_id text, apply_state smallint, price_credits bigint, price_khash bigint, queued_at timestamp with time zone, applied_at timestamp with time zone, failed_at timestamp with time zone, refunded_at timestamp with time zone)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 20
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID := auth.uid();
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'not authenticated' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY
    SELECT b.build_id, b.lot_id, b.action_kind::SMALLINT, b.schematic_id,
           b.apply_state::SMALLINT, b.price_credits, b.price_khash,
           b.queued_at, b.applied_at, b.failed_at, b.refunded_at
      FROM mc.lot_build_log b
     WHERE b.actor_user_id = v_uid
     ORDER BY b.queued_at DESC, b.build_id DESC
     LIMIT LEAST(GREATEST(COALESCE(p_limit, 20), 1), 100);
END;
$function$;

ALTER FUNCTION public.proxy_list_my_builds(p_limit integer) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_list_my_builds(p_limit integer) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_list_my_builds(p_limit integer) IS
    'The caller''s own build and demolish jobs, newest first, with how each ended and whether its price was refunded. Leaves out apply_error, which is the worker''s own text.';

CREATE OR REPLACE FUNCTION mc.lot_build_queue_stats()
 RETURNS TABLE(unfinished bigint, oldest_seconds double precision)
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
    SELECT count(*),
           COALESCE(EXTRACT(EPOCH FROM now() - min(b.queued_at)), 0)::DOUBLE PRECISION
      FROM mc.lot_build_log b
     WHERE b.apply_state IN (0, 3);
$function$;

ALTER FUNCTION mc.lot_build_queue_stats() OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.lot_build_queue_stats() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.lot_build_queue_stats() TO service_role, pg_monitor;
COMMENT ON FUNCTION mc.lot_build_queue_stats() IS
    'Jobs not finished and the age of the oldest, read by the CNPG metrics exporter for the McLotBuildStuck alert.';
GRANT USAGE ON SCHEMA mc TO pg_monitor;

-- Nothing else requeues a claim whose worker died.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
          FROM cron.job WHERE jobname = 'mc-requeue-stale-lot-builds';
        PERFORM cron.schedule(
            'mc-requeue-stale-lot-builds',
            '*/5 * * * *',
            $cron$SELECT * FROM mc.service_requeue_stale_claims(600, 128);$cron$
        );
    ELSE
        RAISE NOTICE 'pg_cron not installed; skipping mc-requeue-stale-lot-builds';
    END IF;
END;
$$;

-- migrate:down

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM mc.lot_build_log WHERE refunded_at IS NOT NULL) THEN
        RAISE EXCEPTION 'refunded builds exist; without refunded_at they could be retried for free';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
          FROM cron.job WHERE jobname = 'mc-requeue-stale-lot-builds';
    END IF;
END;
$$;

DROP FUNCTION IF EXISTS mc.lot_build_queue_stats();
REVOKE USAGE ON SCHEMA mc FROM pg_monitor;
DROP FUNCTION IF EXISTS public.proxy_list_my_builds(integer);

CREATE OR REPLACE FUNCTION mc.service_claim_pending_builds(p_worker_id text, p_limit integer DEFAULT 32)
 RETURNS TABLE(build_id text, lot_id text, actor_user_id uuid, action_kind smallint, schematic_id text, queued_at timestamp with time zone, world text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, anchor_y smallint, resource_path text, dims_x smallint, dims_y smallint, dims_z smallint)
 LANGUAGE plpgsql
 SECURITY DEFINER ROWS 32
 SET search_path TO ''
AS $function$
BEGIN
    IF p_worker_id IS NULL OR btrim(p_worker_id) = '' THEN
        RAISE EXCEPTION 'worker_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF length(p_worker_id) > 128 THEN
        RAISE EXCEPTION 'worker_id too long (max 128)' USING ERRCODE = '22001';
    END IF;

    -- Final ORDER BY because UPDATE...RETURNING is unordered; workers
    -- process the batch in queued order. p_limit=0 is dry-poll.
    RETURN QUERY
    WITH picked AS (
        SELECT build_id
          FROM mc.lot_build_log
         WHERE apply_state = 0
           AND attempt_count < 5
         ORDER BY queued_at, build_id
         LIMIT GREATEST(0, LEAST(COALESCE(p_limit, 32), 256))
         FOR NO KEY UPDATE SKIP LOCKED
    ),
    nowish AS (SELECT clock_timestamp() AS ts),
    claimed AS (
        UPDATE mc.lot_build_log b
           SET apply_state     = 3,
               claimed_at      = nowish.ts,
               claimed_by      = p_worker_id,
               attempt_count   = b.attempt_count + 1,
               last_attempt_at = nowish.ts
          FROM picked, nowish
         WHERE b.build_id = picked.build_id
        RETURNING b.build_id, b.lot_id, b.actor_user_id,
                  b.action_kind, b.schematic_id, b.queued_at
    )
    -- Denormalize lot + schematic so workers skip follow-up reads.
    SELECT c.build_id, c.lot_id, c.actor_user_id, c.action_kind::SMALLINT,
           c.schematic_id, c.queued_at,
           l.world, l.chunk_x_min, l.chunk_x_max,
           l.chunk_z_min, l.chunk_z_max,
           l.block_x_min, l.block_x_max,
           l.block_z_min, l.block_z_max, l.anchor_y,
           s.resource_path, s.dims_x, s.dims_y, s.dims_z
      FROM claimed c
      JOIN mc.lot l ON l.lot_id = c.lot_id
      LEFT JOIN mc.schematic s ON s.schematic_id = c.schematic_id
     ORDER BY c.queued_at, c.build_id;
END;
$function$;

CREATE OR REPLACE FUNCTION mc.service_repair_orphan_transitional(p_dry_run boolean DEFAULT true)
 RETURNS TABLE(lot_id text, prior_state smallint, new_state smallint, latest_build_id text, latest_apply_state smallint, latest_failed_at timestamp with time zone, latest_apply_error text)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    -- Candidates first; UPDATE RETURNING sees NEW only, so prior_state
    -- needs to be captured before the write.
    IF p_dry_run THEN
        RETURN QUERY
        SELECT c.lot_id,
               c.prior_state,
               c.new_state,
               c.latest_build_id,
               c.latest_apply_state,
               c.latest_failed_at,
               c.latest_apply_error
          FROM (
            SELECT l.lot_id,
                   l.state::SMALLINT AS prior_state,
                   (CASE WHEN l.current_schematic_id IS NULL THEN 1 ELSE 2 END)::SMALLINT AS new_state,
                   latest.build_id        AS latest_build_id,
                   latest.apply_state::SMALLINT AS latest_apply_state,
                   latest.failed_at       AS latest_failed_at,
                   latest.apply_error     AS latest_apply_error
              FROM mc.lot l
              LEFT JOIN mc.lot_build_log b
                ON b.lot_id = l.lot_id
               AND b.apply_state IN (0, 3)
              LEFT JOIN LATERAL (
                SELECT build_id, apply_state, failed_at, apply_error
                  FROM mc.lot_build_log
                 WHERE lot_id = l.lot_id
                 ORDER BY queued_at DESC, build_id DESC
                 LIMIT 1
              ) latest ON TRUE
             WHERE l.state IN (3, 4)
               AND b.build_id IS NULL
          ) c;
    ELSE
        RETURN QUERY
        WITH candidates AS (
            SELECT l.lot_id,
                   l.state::SMALLINT AS prior_state,
                   (CASE WHEN l.current_schematic_id IS NULL THEN 1 ELSE 2 END)::SMALLINT AS new_state,
                   latest.build_id        AS latest_build_id,
                   latest.apply_state::SMALLINT AS latest_apply_state,
                   latest.failed_at       AS latest_failed_at,
                   latest.apply_error     AS latest_apply_error
              FROM mc.lot l
              LEFT JOIN mc.lot_build_log b
                ON b.lot_id = l.lot_id
               AND b.apply_state IN (0, 3)
              LEFT JOIN LATERAL (
                SELECT build_id, apply_state, failed_at, apply_error
                  FROM mc.lot_build_log
                 WHERE lot_id = l.lot_id
                 ORDER BY queued_at DESC, build_id DESC
                 LIMIT 1
              ) latest ON TRUE
             WHERE l.state IN (3, 4)
               AND b.build_id IS NULL
        ),
        updated AS (
            UPDATE mc.lot l
               SET state = c.new_state
              FROM candidates c
             WHERE l.lot_id = c.lot_id
            RETURNING l.lot_id
        )
        SELECT c.lot_id, c.prior_state, c.new_state,
               c.latest_build_id, c.latest_apply_state,
               c.latest_failed_at, c.latest_apply_error
          FROM candidates c
          JOIN updated u ON u.lot_id = c.lot_id;
    END IF;
END;
$function$;

CREATE OR REPLACE FUNCTION mc.service_mark_build_failed(p_build_id text, p_worker_id text, p_error text)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_lot_id               TEXT;
    v_action_kind          SMALLINT;
    v_lot_state_before     SMALLINT;
    v_schematic_id_before  TEXT;
    v_rowcount             INTEGER;
BEGIN
    IF p_build_id IS NULL OR btrim(p_build_id) = '' THEN
        RAISE EXCEPTION 'build_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_worker_id IS NULL OR btrim(p_worker_id) = '' THEN
        RAISE EXCEPTION 'worker_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF length(p_worker_id) > 128 THEN
        RAISE EXCEPTION 'worker_id too long (max 128)' USING ERRCODE = '22001';
    END IF;

    UPDATE mc.lot_build_log
       SET apply_state = 2,
           apply_error = left(
               COALESCE(NULLIF(btrim(p_error), ''), 'worker reported failure'),
               2048),
           failed_at = clock_timestamp(),
           applied_at = NULL,
           claimed_at = NULL,
           claimed_by = NULL
     WHERE build_id = p_build_id
       AND apply_state = 3
       AND claimed_by = p_worker_id
    RETURNING lot_id, action_kind, lot_state_before, schematic_id_before
        INTO v_lot_id, v_action_kind, v_lot_state_before, v_schematic_id_before;

    IF NOT FOUND THEN
        RETURN FALSE;
    END IF;

    -- Restore from snapshot when present (state AND schematic). Fall
    -- back to the legacy schematic heuristic for rows queued before
    -- snapshot columns existed.
    UPDATE mc.lot
       SET state = CASE
              WHEN v_lot_state_before IS NOT NULL THEN v_lot_state_before
              WHEN v_action_kind = 1 THEN 2
              WHEN current_schematic_id IS NULL THEN 1
              ELSE 2
           END,
           current_schematic_id = CASE
              WHEN v_lot_state_before IS NULL THEN current_schematic_id
              WHEN v_lot_state_before IN (0, 1) THEN NULL
              WHEN v_lot_state_before IN (2, 4) THEN v_schematic_id_before
              ELSE current_schematic_id
           END
     WHERE lot_id = v_lot_id
       AND state IN (3, 4);
    GET DIAGNOSTICS v_rowcount = ROW_COUNT;
    IF v_rowcount <> 1 THEN
        RAISE EXCEPTION 'lot % not in active build/demolish state at failure ACK time', v_lot_id
            USING ERRCODE = '22023';
    END IF;

    RETURN TRUE;
END;
$function$;

CREATE OR REPLACE FUNCTION mc.service_requeue_stale_claims(p_older_than_seconds integer DEFAULT 300, p_limit integer DEFAULT 128)
 RETURNS TABLE(requeued_count integer, exhausted_count integer)
 LANGUAGE sql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
    -- Under-cap stale claims requeue; at-cap stale claims fail and
    -- release the lot — prevents poisoned rows from blocking via
    -- the partial one-active-per-lot unique slot.
    WITH picked AS (
        SELECT build_id, lot_id, action_kind, attempt_count,
               lot_state_before, schematic_id_before
          FROM mc.lot_build_log
         WHERE apply_state = 3
           AND claimed_at IS NOT NULL
           AND claimed_at < clock_timestamp()
                          - make_interval(secs =>
                              LEAST(GREATEST(1, COALESCE(p_older_than_seconds, 300)), 86400))
         ORDER BY claimed_at, build_id
         LIMIT GREATEST(0, LEAST(COALESCE(p_limit, 128), 512))
         FOR NO KEY UPDATE SKIP LOCKED
    ),
    requeued AS (
        UPDATE mc.lot_build_log b
           SET apply_state = 0,
               claimed_at = NULL,
               claimed_by = NULL
          FROM picked p
         WHERE b.build_id = p.build_id
           AND p.attempt_count < 5
        RETURNING 1
    ),
    exhausted AS (
        UPDATE mc.lot_build_log b
           SET apply_state = 2,
               apply_error = 'retry budget exhausted after stale claim recovery',
               failed_at = clock_timestamp(),
               claimed_at = NULL,
               claimed_by = NULL
          FROM picked p
         WHERE b.build_id = p.build_id
           AND p.attempt_count >= 5
        RETURNING b.lot_id, b.action_kind, b.lot_state_before, b.schematic_id_before
    ),
    -- Snapshot-based release: restore state AND schematic together
    -- when the snapshot exists; else fall back to the legacy heuristic.
    released AS (
        UPDATE mc.lot l
           SET state = CASE
                  WHEN e.lot_state_before IS NOT NULL THEN e.lot_state_before
                  WHEN e.action_kind = 1 THEN 2
                  WHEN l.current_schematic_id IS NULL THEN 1
                  ELSE 2
               END,
               current_schematic_id = CASE
                  WHEN e.lot_state_before IS NULL THEN l.current_schematic_id
                  WHEN e.lot_state_before IN (0, 1) THEN NULL
                  WHEN e.lot_state_before IN (2, 4) THEN e.schematic_id_before
                  ELSE l.current_schematic_id
               END
          FROM exhausted e
         WHERE l.lot_id = e.lot_id
           AND l.state IN (3, 4)
        RETURNING 1
    )
    SELECT
        (SELECT COUNT(*)::INTEGER FROM requeued),
        (SELECT COUNT(*)::INTEGER FROM exhausted);
$function$;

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

CREATE OR REPLACE FUNCTION mc.service_release_user_lots(p_user_id uuid, p_force boolean DEFAULT false)
 RETURNS TABLE(lot_id text, prior_state smallint)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null' USING ERRCODE = '22004';
    END IF;

    -- Job-driven guard: drifted system could have apply_state IN (0,3)
    -- rows even when no lot is in state (3,4). Check the build_log
    -- side directly so the guard is the source of truth.
    IF NOT p_force AND EXISTS (
        SELECT 1
          FROM mc.lot l
          JOIN mc.lot_build_log b ON b.lot_id = l.lot_id
         WHERE l.owner_user_id = p_user_id
           AND b.apply_state IN (0, 3)
    ) THEN
        RAISE EXCEPTION 'user % has active build jobs; pass p_force = TRUE to override',
            p_user_id USING ERRCODE = '22023';
    END IF;

    -- p_force: cancel any active build/demolish jobs first so worker
    -- ACKs against the now-vacant lots can't violate
    -- mc_lot_owner_state_chk or leave stuck claimed rows. Cancelled
    -- (4) is distinct from failed (2) so retry/listing/dashboards can
    -- tell the difference.
    IF p_force THEN
        UPDATE mc.lot_build_log b
           SET apply_state = 4,
               apply_error = 'cancelled by forced user lot release',
               failed_at = NULL,
               claimed_at = NULL,
               claimed_by = NULL
          FROM mc.lot l
         WHERE b.lot_id = l.lot_id
           AND l.owner_user_id = p_user_id
           AND b.apply_state IN (0, 3);
    END IF;

    -- candidates CTE pins the prior state before the UPDATE so
    -- RETURNING can surface it (UPDATE...RETURNING reads NEW).
    RETURN QUERY
    WITH candidates AS (
        SELECT l.lot_id, l.state::SMALLINT AS prior_state
          FROM mc.lot l
         WHERE l.owner_user_id = p_user_id
    ),
    cleared AS (
        UPDATE mc.lot l
           SET state = 0,
               owner_user_id = NULL,
               current_schematic_id = NULL
          FROM candidates c
         WHERE l.lot_id = c.lot_id
        RETURNING l.lot_id, c.prior_state
    )
    SELECT cleared.lot_id, cleared.prior_state FROM cleared;
END;
$function$;

DROP FUNCTION IF EXISTS mc._fail_build(text, text);
DROP FUNCTION IF EXISTS mc._refund_build(text);

ALTER TABLE mc.lot_build_log
    DROP CONSTRAINT mc_lot_build_log_refund_chk,
    DROP COLUMN refunded_at,
    DROP COLUMN refund_credits_ledger_id,
    DROP COLUMN refund_khash_ledger_id;

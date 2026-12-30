-- Lot, schematic and build-queue RPCs (mc.*) and their PostgREST proxies (public.proxy_*).
-- Depends on mc_lot.sql and wallet.

BEGIN;

CREATE OR REPLACE FUNCTION mc._derive_idem_key(p_key uuid, p_tag text)
 RETURNS uuid
 LANGUAGE sql
 IMMUTABLE PARALLEL SAFE STRICT
 SET search_path TO ''
AS $function$
    -- pgcrypto lives in extensions schema on Supabase. SHA-256 truncated
    -- to 128 bits = UUID-sized digest.
    SELECT substr(encode(extensions.digest(p_key::text || ':' || p_tag, 'sha256'), 'hex'), 1, 32)::uuid;
$function$;

ALTER FUNCTION mc._derive_idem_key(p_key uuid, p_tag text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc._derive_idem_key(p_key uuid, p_tag text) FROM PUBLIC, service_role;

CREATE OR REPLACE FUNCTION mc.trg_lot_updated_at()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO ''
AS $function$
BEGIN
    IF NEW.owner_user_id        IS DISTINCT FROM OLD.owner_user_id
       OR NEW.current_schematic_id IS DISTINCT FROM OLD.current_schematic_id
       OR NEW.state                IS DISTINCT FROM OLD.state
       OR NEW.flags                IS DISTINCT FROM OLD.flags
       OR NEW.price_credits        IS DISTINCT FROM OLD.price_credits
       OR NEW.price_khash          IS DISTINCT FROM OLD.price_khash
       OR NEW.world                IS DISTINCT FROM OLD.world
       OR NEW.chunk_x_range        IS DISTINCT FROM OLD.chunk_x_range
       OR NEW.chunk_z_range        IS DISTINCT FROM OLD.chunk_z_range
       OR NEW.anchor_y             IS DISTINCT FROM OLD.anchor_y
    THEN
        NEW.updated_at := NOW();
    END IF;
    RETURN NEW;
END;
$function$;

ALTER FUNCTION mc.trg_lot_updated_at() OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.trg_lot_updated_at() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.trg_lot_updated_at() TO service_role;

CREATE OR REPLACE FUNCTION mc._user_account_id(p_user_id uuid)
 RETURNS uuid
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
    -- wallet.account partial unique (kind='user', user_id) enforces
    -- single match; no LIMIT 1 so duplicates raise instead of hide.
    SELECT a.id
    FROM wallet.account a
    WHERE a.kind = 'user' AND a.user_id = p_user_id;
$function$;

ALTER FUNCTION mc._user_account_id(p_user_id uuid) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc._user_account_id(p_user_id uuid) FROM PUBLIC, service_role;

CREATE OR REPLACE FUNCTION mc.service_list_lots(p_world text DEFAULT NULL::text, p_state smallint DEFAULT NULL::smallint, p_owner_user_id uuid DEFAULT NULL::uuid, p_limit integer DEFAULT 256, p_offset integer DEFAULT 0, p_after_world text DEFAULT NULL::text, p_after_chunk_x integer DEFAULT NULL::integer, p_after_chunk_z integer DEFAULT NULL::integer, p_after_lot_id text DEFAULT NULL::text)
 RETURNS TABLE(lot_id text, world text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, owner_user_id uuid, current_schematic_id text, state smallint, price_credits bigint, price_khash bigint, created_at timestamp with time zone, updated_at timestamp with time zone)
 LANGUAGE sql
 STABLE SECURITY DEFINER ROWS 256
 SET search_path TO ''
AS $function$
    SELECT l.lot_id,
           l.world,
           l.chunk_x_min,
           l.chunk_x_max,
           l.chunk_z_min,
           l.chunk_z_max,
           l.block_x_min,
           l.block_x_max,
           l.block_z_min,
           l.block_z_max,
           l.chunk_area,
           l.anchor_y,
           l.owner_user_id,
           l.current_schematic_id,
           l.state::SMALLINT,
           l.price_credits,
           l.price_khash,
           l.created_at,
           l.updated_at
    FROM mc.lot l
    WHERE (p_world         IS NULL OR l.world = p_world)
      AND (p_state         IS NULL OR l.state = p_state)
      AND (p_owner_user_id IS NULL OR l.owner_user_id = p_owner_user_id)
      -- Cursor all-or-none. Tuple comparison against any NULL would
      -- silently return no rows; require the full cursor or none.
      AND (
          p_after_lot_id IS NULL
          OR (
              p_after_world   IS NOT NULL
              AND p_after_chunk_x IS NOT NULL
              AND p_after_chunk_z IS NOT NULL
              AND (l.world, l.chunk_x_min, l.chunk_z_min, l.lot_id)
                  > (p_after_world, p_after_chunk_x, p_after_chunk_z, p_after_lot_id)
          )
      )
    ORDER BY l.world, l.chunk_x_min, l.chunk_z_min, l.lot_id
    LIMIT GREATEST(0, LEAST(COALESCE(p_limit, 256), 1024))
    -- OFFSET preserved only for the non-cursor path; cursor callers
    -- should pass 0. Capped at 100000 so a pathological admin call
    -- can't request a multi-million-row deep scan.
    OFFSET CASE
        WHEN p_after_lot_id IS NULL THEN LEAST(GREATEST(0, COALESCE(p_offset, 0)), 100000)
        ELSE 0
    END;
$function$;

ALTER FUNCTION mc.service_list_lots(p_world text, p_state smallint, p_owner_user_id uuid, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_list_lots(p_world text, p_state smallint, p_owner_user_id uuid, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_list_lots(p_world text, p_state smallint, p_owner_user_id uuid, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) TO service_role;

CREATE OR REPLACE FUNCTION mc.service_get_lot(p_lot_id text)
 RETURNS TABLE(lot_id text, world text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, owner_user_id uuid, current_schematic_id text, state smallint, price_credits bigint, price_khash bigint, created_at timestamp with time zone, updated_at timestamp with time zone)
 LANGUAGE sql
 STABLE SECURITY DEFINER ROWS 1
 SET search_path TO ''
AS $function$
    SELECT l.lot_id, l.world,
           l.chunk_x_min, l.chunk_x_max,
           l.chunk_z_min, l.chunk_z_max,
           l.block_x_min, l.block_x_max,
           l.block_z_min, l.block_z_max,
           l.chunk_area, l.anchor_y,
           l.owner_user_id, l.current_schematic_id,
           l.state::SMALLINT, l.price_credits, l.price_khash,
           l.created_at, l.updated_at
    FROM mc.lot l
    WHERE l.lot_id = p_lot_id;
$function$;

ALTER FUNCTION mc.service_get_lot(p_lot_id text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_get_lot(p_lot_id text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_get_lot(p_lot_id text) TO service_role;

CREATE OR REPLACE FUNCTION mc.service_list_schematics(p_category text DEFAULT NULL::text, p_only_enabled boolean DEFAULT true)
 RETURNS TABLE(schematic_id text, name text, category text, tier smallint, dims_x smallint, dims_y smallint, dims_z smallint, price_credits bigint, price_khash bigint, resource_path text, enabled boolean, created_at timestamp with time zone)
 LANGUAGE sql
 STABLE SECURITY DEFINER ROWS 64
 SET search_path TO ''
AS $function$
    SELECT s.schematic_id, s.name, s.category, s.tier,
           s.dims_x, s.dims_y, s.dims_z,
           s.price_credits, s.price_khash,
           s.resource_path, s.enabled, s.created_at
    FROM mc.schematic s
    WHERE (p_category IS NULL OR s.category = p_category)
      AND (NOT p_only_enabled OR s.enabled)
    ORDER BY s.category, s.tier, s.name;
$function$;

ALTER FUNCTION mc.service_list_schematics(p_category text, p_only_enabled boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_list_schematics(p_category text, p_only_enabled boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_list_schematics(p_category text, p_only_enabled boolean) TO service_role;

CREATE OR REPLACE FUNCTION mc.lot_builds_open()
 RETURNS boolean
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
    SELECT EXISTS (
        SELECT 1
          FROM mc.lot_build_worker_seen w
         WHERE w.seen_at > clock_timestamp() - interval '5 minutes'
    );
$function$;

ALTER FUNCTION mc.lot_builds_open() OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.lot_builds_open() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.lot_builds_open() TO service_role;
COMMENT ON FUNCTION mc.lot_builds_open() IS
    'Whether a worker has asked for lot builds in the last 5 minutes. While none has, service_queue_build_on_lot refuses an order before it is charged.';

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

    -- A worker that asks for work is what opens mc.lot_builds_open().
    IF COALESCE(p_limit, 32) > 0 THEN
        INSERT INTO mc.lot_build_worker_seen AS w (worker_id, seen_at)
        VALUES (p_worker_id, clock_timestamp())
        ON CONFLICT (singleton) DO UPDATE
           SET worker_id = EXCLUDED.worker_id, seen_at = EXCLUDED.seen_at;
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

ALTER FUNCTION mc.service_claim_pending_builds(p_worker_id text, p_limit integer) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_claim_pending_builds(p_worker_id text, p_limit integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_claim_pending_builds(p_worker_id text, p_limit integer) TO service_role;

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

ALTER FUNCTION mc.service_requeue_stale_claims(p_older_than_seconds integer, p_limit integer) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_requeue_stale_claims(p_older_than_seconds integer, p_limit integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_requeue_stale_claims(p_older_than_seconds integer, p_limit integer) TO service_role;

CREATE OR REPLACE FUNCTION mc.service_mark_build_applied(p_build_id text, p_worker_id text)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_lot_id        TEXT;
    v_action_kind   SMALLINT;
    v_schematic_id  TEXT;
    v_rowcount      INTEGER;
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

    -- Worker-bound ACK: claimed_by must match.
    UPDATE mc.lot_build_log
       SET apply_state = 1,
           applied_at = clock_timestamp(),
           claimed_at = NULL,
           claimed_by = NULL
     WHERE build_id = p_build_id
       AND apply_state = 3
       AND claimed_by = p_worker_id
    RETURNING lot_id, action_kind, schematic_id
        INTO v_lot_id, v_action_kind, v_schematic_id;

    IF NOT FOUND THEN
        RETURN FALSE;
    END IF;

    IF v_action_kind = 0 THEN
        UPDATE mc.lot
           SET state = 2,
               current_schematic_id = v_schematic_id
         WHERE lot_id = v_lot_id
           AND state = 3;
        GET DIAGNOSTICS v_rowcount = ROW_COUNT;
        IF v_rowcount <> 1 THEN
            RAISE EXCEPTION 'lot % not in under_build state at ACK time', v_lot_id
                USING ERRCODE = '22023';
        END IF;
    ELSIF v_action_kind = 1 THEN
        UPDATE mc.lot
           SET state = 1,
               current_schematic_id = NULL
         WHERE lot_id = v_lot_id
           AND state = 4;
        GET DIAGNOSTICS v_rowcount = ROW_COUNT;
        IF v_rowcount <> 1 THEN
            RAISE EXCEPTION 'lot % not in demolishing state at ACK time', v_lot_id
                USING ERRCODE = '22023';
        END IF;
    END IF;

    RETURN TRUE;
END;
$function$;

ALTER FUNCTION mc.service_mark_build_applied(p_build_id text, p_worker_id text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_mark_build_applied(p_build_id text, p_worker_id text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_mark_build_applied(p_build_id text, p_worker_id text) TO service_role;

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

ALTER FUNCTION mc.service_mark_build_failed(p_build_id text, p_worker_id text, p_error text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_mark_build_failed(p_build_id text, p_worker_id text, p_error text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_mark_build_failed(p_build_id text, p_worker_id text, p_error text) TO service_role;

CREATE OR REPLACE FUNCTION mc._refuse_other_price(p_what text, p_price_credits bigint, p_price_khash bigint, p_expected_credits bigint, p_expected_khash bigint)
 RETURNS void
 LANGUAGE plpgsql
 IMMUTABLE
 SET search_path TO ''
AS $function$
BEGIN
    IF p_expected_credits IS DISTINCT FROM p_price_credits
       OR p_expected_khash IS DISTINCT FROM p_price_khash THEN
        -- "must be" makes a service that predates the DETAIL answer 400, not an outage.
        RAISE EXCEPTION '% costs % credits and % khash; the price sent must be the same',
            p_what, p_price_credits, p_price_khash
            USING ERRCODE = '22023',
                  DETAIL = jsonb_build_object(
                      'price_credits', p_price_credits,
                      'price_khash', p_price_khash)::text;
    END IF;
END;
$function$;

ALTER FUNCTION mc._refuse_other_price(p_what text, p_price_credits bigint, p_price_khash bigint, p_expected_credits bigint, p_expected_khash bigint) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc._refuse_other_price(p_what text, p_price_credits bigint, p_price_khash bigint, p_expected_credits bigint, p_expected_khash bigint) FROM PUBLIC, service_role;

CREATE OR REPLACE FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid DEFAULT gen_random_uuid(), p_expected_credits bigint DEFAULT NULL::bigint, p_expected_khash bigint DEFAULT NULL::bigint)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_existing_purchase_id TEXT;
    v_existing_lot         TEXT;
    v_existing_buyer       UUID;
    v_lot_state            SMALLINT;
    v_price_credits        BIGINT;
    v_price_khash          BIGINT;
    v_account_id           UUID;
    v_credits_ledger_id    BIGINT;
    v_khash_ledger_id      BIGINT;
    v_purchase_id          TEXT;
BEGIN
    -- service_role callers can hit this directly; mirror the cheap
    -- public-wrapper guards inline so a bad arg surfaces a clear error
    -- before the advisory lock or the lot-row FOR UPDATE.
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null' USING ERRCODE = '22004';
    END IF;
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key cannot be null' USING ERRCODE = '22004';
    END IF;

    -- Advisory lock: serialize same-key retries before the existing-row
    -- check; namespace by op so cross-op key reuse doesn't deadlock.
    PERFORM pg_advisory_xact_lock(hashtextextended('mc.purchase:' || p_idempotency_key::text, 0));

    SELECT purchase_id, lot_id, buyer_user_id
      INTO v_existing_purchase_id, v_existing_lot, v_existing_buyer
      FROM mc.lot_purchase
     WHERE idempotency_key = p_idempotency_key;
    IF FOUND THEN
        IF v_existing_lot <> p_lot_id OR v_existing_buyer <> p_user_id THEN
            RAISE EXCEPTION 'idempotency_key % already used for a different lot/buyer',
                p_idempotency_key USING ERRCODE = '22023';
        END IF;
        RETURN v_existing_purchase_id;
    END IF;

    SELECT state, price_credits, price_khash
      INTO v_lot_state, v_price_credits, v_price_khash
      FROM mc.lot
     WHERE lot_id = p_lot_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'lot % does not exist', p_lot_id USING ERRCODE = 'P0002';
    END IF;
    IF v_lot_state <> 0 THEN
        RAISE EXCEPTION 'lot % is not vacant (state=%)', p_lot_id, v_lot_state
            USING ERRCODE = '22023';
    END IF;

    PERFORM mc._refuse_other_price('lot ' || p_lot_id, v_price_credits, v_price_khash,
                                   p_expected_credits, p_expected_khash);

    v_account_id := mc._user_account_id(p_user_id);
    IF v_account_id IS NULL THEN
        RAISE EXCEPTION 'user % has no wallet account', p_user_id
            USING ERRCODE = 'P0002';
    END IF;

    IF v_price_credits > 0 THEN
        v_credits_ledger_id := wallet.service_debit(
            v_account_id,
            'credits'::wallet.currency_kind,
            v_price_credits,
            'purchase'::wallet.source_kind,
            'mc.lot.purchase:' || p_lot_id,
            'mc.lot',
            NULL,
            mc._derive_idem_key(p_idempotency_key, 'credits')
        );
    END IF;
    IF v_price_khash > 0 THEN
        v_khash_ledger_id := wallet.service_debit(
            v_account_id,
            'khash'::wallet.currency_kind,
            v_price_khash,
            'purchase'::wallet.source_kind,
            'mc.lot.purchase:' || p_lot_id,
            'mc.lot',
            NULL,
            mc._derive_idem_key(p_idempotency_key, 'khash')
        );
    END IF;

    INSERT INTO mc.lot_purchase (
        lot_id, buyer_user_id, price_credits, price_khash,
        wallet_credits_ledger_id, wallet_khash_ledger_id,
        idempotency_key
    ) VALUES (
        p_lot_id, p_user_id, v_price_credits, v_price_khash,
        v_credits_ledger_id, v_khash_ledger_id,
        p_idempotency_key
    )
    RETURNING purchase_id INTO v_purchase_id;

    DECLARE v_rowcount INTEGER;
    BEGIN
        UPDATE mc.lot
           SET state = 1,
               owner_user_id = p_user_id
         WHERE lot_id = p_lot_id
           AND state = 0;
        GET DIAGNOSTICS v_rowcount = ROW_COUNT;
        IF v_rowcount <> 1 THEN
            RAISE EXCEPTION 'lot % no longer vacant at purchase commit', p_lot_id
                USING ERRCODE = '22023';
        END IF;
    END;

    RETURN v_purchase_id;
END;
$function$;

ALTER FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) TO service_role;

CREATE OR REPLACE FUNCTION mc.service_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_user_id uuid, p_idempotency_key uuid DEFAULT gen_random_uuid())
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_existing_build_id    TEXT;
    v_existing_lot         TEXT;
    v_existing_schematic   TEXT;
    v_existing_actor       UUID;
    v_lot_owner            UUID;
    v_lot_state            SMALLINT;
    v_lot_schematic_before TEXT;
    v_lot_anchor_y         SMALLINT;
    v_lot_chunk_area       INTEGER;
    v_lot_dx_blocks        INTEGER;
    v_lot_dz_blocks        INTEGER;
    v_sch_dims_x           SMALLINT;
    v_sch_dims_y           SMALLINT;
    v_sch_dims_z           SMALLINT;
    v_sch_price_credits    BIGINT;
    v_sch_price_khash      BIGINT;
    v_sch_enabled          BOOLEAN;
    v_account_id           UUID;
    v_credits_ledger_id    BIGINT;
    v_khash_ledger_id      BIGINT;
    v_build_id             TEXT;
BEGIN
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_schematic_id IS NULL OR btrim(p_schematic_id) = '' THEN
        RAISE EXCEPTION 'schematic_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null' USING ERRCODE = '22004';
    END IF;
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key cannot be null' USING ERRCODE = '22004';
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended('mc.build:' || p_idempotency_key::text, 0));

    SELECT build_id, lot_id, schematic_id, actor_user_id
      INTO v_existing_build_id, v_existing_lot, v_existing_schematic, v_existing_actor
      FROM mc.lot_build_log
     WHERE idempotency_key = p_idempotency_key;
    IF FOUND THEN
        IF v_existing_lot <> p_lot_id
           OR v_existing_schematic IS DISTINCT FROM p_schematic_id
           OR v_existing_actor <> p_user_id THEN
            RAISE EXCEPTION 'idempotency_key % already used for a different build request',
                p_idempotency_key USING ERRCODE = '22023';
        END IF;
        RETURN v_existing_build_id;
    END IF;

    IF NOT mc.lot_builds_open() THEN
        RAISE EXCEPTION 'lot builds are not open: no server is building right now'
            USING ERRCODE = '55000';
    END IF;

    SELECT owner_user_id, state, current_schematic_id, anchor_y,
           chunk_area,
           block_x_max - block_x_min + 1,
           block_z_max - block_z_min + 1
      INTO v_lot_owner, v_lot_state, v_lot_schematic_before, v_lot_anchor_y,
           v_lot_chunk_area,
           v_lot_dx_blocks,
           v_lot_dz_blocks
      FROM mc.lot
     WHERE lot_id = p_lot_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'lot % does not exist', p_lot_id USING ERRCODE = 'P0002';
    END IF;
    IF v_lot_owner IS NULL OR v_lot_owner <> p_user_id THEN
        RAISE EXCEPTION 'user % does not own lot %', p_user_id, p_lot_id
            USING ERRCODE = '42501';
    END IF;
    IF v_lot_state NOT IN (1, 2) THEN
        RAISE EXCEPTION 'lot % is not in a buildable state (state=%)',
            p_lot_id, v_lot_state USING ERRCODE = '22023';
    END IF;

    SELECT dims_x, dims_y, dims_z,
           price_credits, price_khash, enabled
      INTO v_sch_dims_x, v_sch_dims_y, v_sch_dims_z,
           v_sch_price_credits, v_sch_price_khash, v_sch_enabled
      FROM mc.schematic
     WHERE schematic_id = p_schematic_id;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'schematic % does not exist', p_schematic_id
            USING ERRCODE = 'P0002';
    END IF;
    IF NOT v_sch_enabled THEN
        RAISE EXCEPTION 'schematic % is disabled', p_schematic_id
            USING ERRCODE = '22023';
    END IF;

    IF v_sch_dims_x > v_lot_dx_blocks OR v_sch_dims_z > v_lot_dz_blocks THEN
        RAISE EXCEPTION 'schematic % (%x%) does not fit lot % (%x%)',
            p_schematic_id, v_sch_dims_x, v_sch_dims_z,
            p_lot_id, v_lot_dx_blocks, v_lot_dz_blocks
            USING ERRCODE = '22023';
    END IF;
    IF v_lot_anchor_y + v_sch_dims_y > 319 THEN
        RAISE EXCEPTION 'schematic % at anchor_y=% exceeds world height',
            p_schematic_id, v_lot_anchor_y USING ERRCODE = '22023';
    END IF;

    -- Phase-0 cap; lifted once tick-chunked paste pipeline is stable.
    IF v_lot_chunk_area > 64 THEN
        RAISE EXCEPTION 'lot % exceeds phase-0 build cap (chunks=%, max=64)',
            p_lot_id, v_lot_chunk_area USING ERRCODE = '22023';
    END IF;

    v_account_id := mc._user_account_id(p_user_id);
    IF v_account_id IS NULL THEN
        RAISE EXCEPTION 'user % has no wallet account', p_user_id
            USING ERRCODE = 'P0002';
    END IF;

    IF v_sch_price_credits > 0 THEN
        v_credits_ledger_id := wallet.service_debit(
            v_account_id,
            'credits'::wallet.currency_kind,
            v_sch_price_credits,
            'purchase'::wallet.source_kind,
            'mc.lot.build:' || p_lot_id || ':' || p_schematic_id,
            'mc.lot_build_log',
            NULL,
            mc._derive_idem_key(p_idempotency_key, 'credits')
        );
    END IF;
    IF v_sch_price_khash > 0 THEN
        v_khash_ledger_id := wallet.service_debit(
            v_account_id,
            'khash'::wallet.currency_kind,
            v_sch_price_khash,
            'purchase'::wallet.source_kind,
            'mc.lot.build:' || p_lot_id || ':' || p_schematic_id,
            'mc.lot_build_log',
            NULL,
            mc._derive_idem_key(p_idempotency_key, 'khash')
        );
    END IF;

    -- Concurrent second queue surfaces as unique_violation on the
    -- partial active-per-lot index; map only that, re-raise others.
    BEGIN
        INSERT INTO mc.lot_build_log (
            lot_id, actor_user_id, action_kind, schematic_id,
            lot_state_before, schematic_id_before,
            price_credits, price_khash,
            wallet_credits_ledger_id, wallet_khash_ledger_id,
            idempotency_key
        ) VALUES (
            p_lot_id, p_user_id, 0, p_schematic_id,
            v_lot_state, v_lot_schematic_before,
            v_sch_price_credits, v_sch_price_khash,
            v_credits_ledger_id, v_khash_ledger_id,
            p_idempotency_key
        )
        RETURNING build_id INTO v_build_id;
    EXCEPTION WHEN unique_violation THEN
        DECLARE
            v_constraint TEXT;
        BEGIN
            GET STACKED DIAGNOSTICS v_constraint = CONSTRAINT_NAME;
            IF v_constraint = 'uq_mc_lot_build_log_one_active_per_lot' THEN
                RAISE EXCEPTION 'lot % already has an active queued/claimed job', p_lot_id
                    USING ERRCODE = '23505';
            END IF;
            RAISE;
        END;
    END;

    DECLARE v_rowcount INTEGER;
    BEGIN
        UPDATE mc.lot
           SET state = 3
         WHERE lot_id = p_lot_id
           AND owner_user_id = p_user_id
           AND state IN (1, 2);
        GET DIAGNOSTICS v_rowcount = ROW_COUNT;
        IF v_rowcount <> 1 THEN
            RAISE EXCEPTION 'lot % no longer in a buildable state at queue commit', p_lot_id
                USING ERRCODE = '22023';
        END IF;
    END;

    RETURN v_build_id;
END;
$function$;

ALTER FUNCTION mc.service_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_user_id uuid, p_idempotency_key uuid) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_user_id uuid, p_idempotency_key uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_user_id uuid, p_idempotency_key uuid) TO service_role;

CREATE OR REPLACE FUNCTION mc.service_queue_demolish_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid DEFAULT gen_random_uuid())
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_existing_build_id    TEXT;
    v_existing_lot         TEXT;
    v_existing_actor       UUID;
    v_existing_action      SMALLINT;
    v_lot_owner            UUID;
    v_lot_state            SMALLINT;
    v_lot_schematic_before TEXT;
    v_build_id             TEXT;
BEGIN
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null' USING ERRCODE = '22004';
    END IF;
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key cannot be null' USING ERRCODE = '22004';
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended('mc.demolish:' || p_idempotency_key::text, 0));

    SELECT build_id, lot_id, actor_user_id, action_kind
      INTO v_existing_build_id, v_existing_lot, v_existing_actor, v_existing_action
      FROM mc.lot_build_log
     WHERE idempotency_key = p_idempotency_key;
    IF FOUND THEN
        IF v_existing_lot <> p_lot_id
           OR v_existing_actor <> p_user_id
           OR v_existing_action <> 1 THEN
            RAISE EXCEPTION 'idempotency_key % already used for a different request',
                p_idempotency_key USING ERRCODE = '22023';
        END IF;
        RETURN v_existing_build_id;
    END IF;

    SELECT owner_user_id, state, current_schematic_id
      INTO v_lot_owner, v_lot_state, v_lot_schematic_before
      FROM mc.lot
     WHERE lot_id = p_lot_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'lot % does not exist', p_lot_id USING ERRCODE = 'P0002';
    END IF;
    IF v_lot_owner IS NULL OR v_lot_owner <> p_user_id THEN
        RAISE EXCEPTION 'user % does not own lot %', p_user_id, p_lot_id
            USING ERRCODE = '42501';
    END IF;
    IF v_lot_state <> 2 THEN
        RAISE EXCEPTION 'lot % has nothing to demolish (state=%)',
            p_lot_id, v_lot_state USING ERRCODE = '22023';
    END IF;

    BEGIN
        INSERT INTO mc.lot_build_log (
            lot_id, actor_user_id, action_kind, schematic_id,
            lot_state_before, schematic_id_before,
            idempotency_key
        ) VALUES (
            p_lot_id, p_user_id, 1, NULL,
            v_lot_state, v_lot_schematic_before,
            p_idempotency_key
        )
        RETURNING build_id INTO v_build_id;
    EXCEPTION WHEN unique_violation THEN
        DECLARE
            v_constraint TEXT;
        BEGIN
            GET STACKED DIAGNOSTICS v_constraint = CONSTRAINT_NAME;
            IF v_constraint = 'uq_mc_lot_build_log_one_active_per_lot' THEN
                RAISE EXCEPTION 'lot % already has an active queued/claimed job', p_lot_id
                    USING ERRCODE = '23505';
            END IF;
            RAISE;
        END;
    END;

    DECLARE v_rowcount INTEGER;
    BEGIN
        UPDATE mc.lot
           SET state = 4
         WHERE lot_id = p_lot_id
           AND owner_user_id = p_user_id
           AND state = 2;
        GET DIAGNOSTICS v_rowcount = ROW_COUNT;
        IF v_rowcount <> 1 THEN
            RAISE EXCEPTION 'lot % no longer demolishable at queue commit', p_lot_id
                USING ERRCODE = '22023';
        END IF;
    END;

    RETURN v_build_id;
END;
$function$;

ALTER FUNCTION mc.service_queue_demolish_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_queue_demolish_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_queue_demolish_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid) TO service_role;

CREATE OR REPLACE FUNCTION mc.proxy_list_lots(p_world text DEFAULT NULL::text, p_state smallint DEFAULT NULL::smallint, p_only_mine boolean DEFAULT false, p_limit integer DEFAULT 256, p_offset integer DEFAULT 0, p_after_world text DEFAULT NULL::text, p_after_chunk_x integer DEFAULT NULL::integer, p_after_chunk_z integer DEFAULT NULL::integer, p_after_lot_id text DEFAULT NULL::text)
 RETURNS TABLE(lot_id text, world text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, owner_user_id uuid, is_owned_by_me boolean, current_schematic_id text, state smallint, price_credits bigint, price_khash bigint)
 LANGUAGE sql
 STABLE SECURITY DEFINER ROWS 256
 SET search_path TO ''
AS $function$
    WITH me AS (SELECT auth.uid() AS uid)
    SELECT l.lot_id,
           l.world,
           l.chunk_x_min,
           l.chunk_x_max,
           l.chunk_z_min,
           l.chunk_z_max,
           l.block_x_min,
           l.block_x_max,
           l.block_z_min,
           l.block_z_max,
           l.chunk_area,
           l.anchor_y,
           l.owner_user_id,
           (l.owner_user_id IS NOT NULL AND l.owner_user_id = me.uid) AS is_owned_by_me,
           l.current_schematic_id,
           l.state::SMALLINT,
           l.price_credits,
           l.price_khash
    FROM mc.lot l, me
    WHERE (p_world IS NULL OR l.world = p_world)
      AND (p_state IS NULL OR l.state = p_state)
      AND (NOT p_only_mine OR (me.uid IS NOT NULL AND l.owner_user_id = me.uid))
      AND (
          p_after_lot_id IS NULL
          OR (
              p_after_world   IS NOT NULL
              AND p_after_chunk_x IS NOT NULL
              AND p_after_chunk_z IS NOT NULL
              AND (l.world, l.chunk_x_min, l.chunk_z_min, l.lot_id)
                  > (p_after_world, p_after_chunk_x, p_after_chunk_z, p_after_lot_id)
          )
      )
    ORDER BY l.world, l.chunk_x_min, l.chunk_z_min, l.lot_id
    LIMIT GREATEST(0, LEAST(COALESCE(p_limit, 256), 1024))
    OFFSET CASE
        WHEN p_after_lot_id IS NULL THEN LEAST(GREATEST(0, COALESCE(p_offset, 0)), 100000)
        ELSE 0
    END;
$function$;

ALTER FUNCTION mc.proxy_list_lots(p_world text, p_state smallint, p_only_mine boolean, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.proxy_list_lots(p_world text, p_state smallint, p_only_mine boolean, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.proxy_list_lots(p_world text, p_state smallint, p_only_mine boolean, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) TO service_role;

CREATE OR REPLACE FUNCTION mc.proxy_list_schematics(p_category text DEFAULT NULL::text)
 RETURNS TABLE(schematic_id text, name text, category text, tier smallint, dims_x smallint, dims_y smallint, dims_z smallint, price_credits bigint, price_khash bigint)
 LANGUAGE sql
 STABLE SECURITY DEFINER ROWS 64
 SET search_path TO ''
AS $function$
    SELECT s.schematic_id, s.name, s.category, s.tier,
           s.dims_x, s.dims_y, s.dims_z,
           s.price_credits, s.price_khash
    FROM mc.schematic s
    WHERE (p_category IS NULL OR s.category = p_category)
      AND s.enabled
    ORDER BY s.category, s.tier, s.name;
$function$;

ALTER FUNCTION mc.proxy_list_schematics(p_category text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.proxy_list_schematics(p_category text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.proxy_list_schematics(p_category text) TO service_role;

CREATE OR REPLACE FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid DEFAULT gen_random_uuid(), p_expected_credits bigint DEFAULT NULL::bigint, p_expected_khash bigint DEFAULT NULL::bigint)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID := auth.uid();
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'not authenticated' USING ERRCODE = '42501';
    END IF;
    RETURN mc.service_purchase_lot(p_lot_id, v_uid, p_idempotency_key, p_expected_credits, p_expected_khash);
END;
$function$;

ALTER FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) TO service_role;

CREATE OR REPLACE FUNCTION mc.proxy_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_idempotency_key uuid DEFAULT gen_random_uuid())
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID := auth.uid();
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'not authenticated' USING ERRCODE = '42501';
    END IF;
    RETURN mc.service_queue_build_on_lot(p_lot_id, p_schematic_id, v_uid, p_idempotency_key);
END;
$function$;

ALTER FUNCTION mc.proxy_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_idempotency_key uuid) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.proxy_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_idempotency_key uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.proxy_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_idempotency_key uuid) TO service_role;

CREATE OR REPLACE FUNCTION mc.proxy_queue_demolish_lot(p_lot_id text, p_idempotency_key uuid DEFAULT gen_random_uuid())
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID := auth.uid();
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'not authenticated' USING ERRCODE = '42501';
    END IF;
    RETURN mc.service_queue_demolish_lot(p_lot_id, v_uid, p_idempotency_key);
END;
$function$;

ALTER FUNCTION mc.proxy_queue_demolish_lot(p_lot_id text, p_idempotency_key uuid) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.proxy_queue_demolish_lot(p_lot_id text, p_idempotency_key uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.proxy_queue_demolish_lot(p_lot_id text, p_idempotency_key uuid) TO service_role;

CREATE OR REPLACE FUNCTION public.proxy_list_lots(p_world text DEFAULT NULL::text, p_state smallint DEFAULT NULL::smallint, p_only_mine boolean DEFAULT false, p_limit integer DEFAULT 256, p_offset integer DEFAULT 0, p_after_world text DEFAULT NULL::text, p_after_chunk_x integer DEFAULT NULL::integer, p_after_chunk_z integer DEFAULT NULL::integer, p_after_lot_id text DEFAULT NULL::text)
 RETURNS TABLE(lot_id text, world text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, owner_user_id uuid, is_owned_by_me boolean, current_schematic_id text, state smallint, price_credits bigint, price_khash bigint)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 256
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    IF p_after_lot_id IS NOT NULL
       AND (p_after_world IS NULL
            OR p_after_chunk_x IS NULL
            OR p_after_chunk_z IS NULL) THEN
        RAISE EXCEPTION 'cursor must include after_world, after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;
    IF p_after_lot_id IS NULL
       AND (p_after_world IS NOT NULL
            OR p_after_chunk_x IS NOT NULL
            OR p_after_chunk_z IS NOT NULL) THEN
        RAISE EXCEPTION 'cursor must include after_world, after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;

    RETURN QUERY SELECT * FROM mc.proxy_list_lots(
        p_world, p_state, p_only_mine, p_limit, p_offset,
        p_after_world, p_after_chunk_x, p_after_chunk_z, p_after_lot_id);
END;
$function$;

ALTER FUNCTION public.proxy_list_lots(p_world text, p_state smallint, p_only_mine boolean, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_list_lots(p_world text, p_state smallint, p_only_mine boolean, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_list_lots(p_world text, p_state smallint, p_only_mine boolean, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) IS
    'Generic lot listing RPC. Prefer the dedicated public.proxy_list_vacant_lots and public.proxy_list_my_active_lots wrappers for dashboard use — those bind hard-coded predicates to the partial INCLUDE indexes. This generic shape stays for admin/compat callers.';

CREATE OR REPLACE FUNCTION public.proxy_list_schematics(p_category text DEFAULT NULL::text)
 RETURNS TABLE(schematic_id text, name text, category text, tier smallint, dims_x smallint, dims_y smallint, dims_z smallint, price_credits bigint, price_khash bigint)
 LANGUAGE sql
 STABLE SECURITY DEFINER ROWS 64
 SET search_path TO ''
AS $function$
    SELECT * FROM mc.proxy_list_schematics(p_category);
$function$;

ALTER FUNCTION public.proxy_list_schematics(p_category text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_list_schematics(p_category text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_list_schematics(p_category text) IS
    'Catalog read: enabled schematics, optionally filtered to a category. Sorted by (category, tier, name). Index-only path via idx_mc_schematic_enabled_category_tier_name_cover.';

CREATE OR REPLACE FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid DEFAULT gen_random_uuid(), p_expected_credits bigint DEFAULT NULL::bigint, p_expected_khash bigint DEFAULT NULL::bigint)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
BEGIN
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    RETURN mc.proxy_purchase_lot(p_lot_id, p_idempotency_key, p_expected_credits, p_expected_khash);
END;
$function$;

ALTER FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) IS
    'Authenticated client RPC: charge wallet + flip the vacant lot to owned. The price has to be the one passed as expected, or nothing is charged. Pass a stable p_idempotency_key on retries so network repeats collapse to the original purchase.';

CREATE OR REPLACE FUNCTION public.proxy_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_idempotency_key uuid DEFAULT gen_random_uuid())
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
BEGIN
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_schematic_id IS NULL OR btrim(p_schematic_id) = '' THEN
        RAISE EXCEPTION 'schematic_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    RETURN mc.proxy_queue_build_on_lot(p_lot_id, p_schematic_id, p_idempotency_key);
END;
$function$;

ALTER FUNCTION public.proxy_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_idempotency_key uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_idempotency_key uuid) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_queue_build_on_lot(p_lot_id text, p_schematic_id text, p_idempotency_key uuid) IS
    'Authenticated client RPC: charge schematic cost + queue a build on a lot the caller owns. Idempotent on p_idempotency_key.';

CREATE OR REPLACE FUNCTION public.proxy_queue_demolish_lot(p_lot_id text, p_idempotency_key uuid DEFAULT gen_random_uuid())
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
BEGIN
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    RETURN mc.proxy_queue_demolish_lot(p_lot_id, p_idempotency_key);
END;
$function$;

ALTER FUNCTION public.proxy_queue_demolish_lot(p_lot_id text, p_idempotency_key uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_queue_demolish_lot(p_lot_id text, p_idempotency_key uuid) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_queue_demolish_lot(p_lot_id text, p_idempotency_key uuid) IS
    'Authenticated client RPC: queue a demolish on a built lot the caller owns. Free in phase 0; idempotent on p_idempotency_key.';

CREATE OR REPLACE FUNCTION public.proxy_service_claim_pending_builds(p_worker_id text, p_limit integer DEFAULT 32)
 RETURNS TABLE(build_id text, lot_id text, actor_user_id uuid, action_kind smallint, schematic_id text, queued_at timestamp with time zone, world text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, anchor_y smallint, resource_path text, dims_x smallint, dims_y smallint, dims_z smallint)
 LANGUAGE plpgsql
 SECURITY DEFINER ROWS 32
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY SELECT * FROM mc.service_claim_pending_builds(p_worker_id, p_limit);
END;
$function$;

ALTER FUNCTION public.proxy_service_claim_pending_builds(p_worker_id text, p_limit integer) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_service_claim_pending_builds(p_worker_id text, p_limit integer) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_service_claim_pending_builds(p_worker_id text, p_limit integer) IS
    'Service-role-only PostgREST bridge for MC worker job claiming. Returns up to p_limit queued build/demolish jobs and marks them apply_state=3 (claimed) atomically via SKIP LOCKED.';

CREATE OR REPLACE FUNCTION public.proxy_service_mark_build_applied(p_build_id text, p_worker_id text)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    RETURN mc.service_mark_build_applied(p_build_id, p_worker_id);
END;
$function$;

ALTER FUNCTION public.proxy_service_mark_build_applied(p_build_id text, p_worker_id text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_service_mark_build_applied(p_build_id text, p_worker_id text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_service_mark_build_applied(p_build_id text, p_worker_id text) IS
    'Service-role-only PostgREST bridge for MC worker success ACK. Only the worker that holds the claim (claimed_by match) may finalize the job.';

CREATE OR REPLACE FUNCTION public.proxy_service_mark_build_failed(p_build_id text, p_worker_id text, p_error text)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    RETURN mc.service_mark_build_failed(p_build_id, p_worker_id, p_error);
END;
$function$;

ALTER FUNCTION public.proxy_service_mark_build_failed(p_build_id text, p_worker_id text, p_error text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_service_mark_build_failed(p_build_id text, p_worker_id text, p_error text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_service_mark_build_failed(p_build_id text, p_worker_id text, p_error text) IS
    'Service-role-only PostgREST bridge for MC worker failure ACK. Same claim-binding as the success path; apply_error is capped at 2048 chars.';

CREATE OR REPLACE FUNCTION public.proxy_service_requeue_stale_claims(p_older_than_seconds integer DEFAULT 300, p_limit integer DEFAULT 128)
 RETURNS TABLE(requeued_count integer, exhausted_count integer)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY SELECT * FROM mc.service_requeue_stale_claims(p_older_than_seconds, p_limit);
END;
$function$;

ALTER FUNCTION public.proxy_service_requeue_stale_claims(p_older_than_seconds integer, p_limit integer) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_service_requeue_stale_claims(p_older_than_seconds integer, p_limit integer) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_service_requeue_stale_claims(p_older_than_seconds integer, p_limit integer) IS
    'Service-role-only PostgREST bridge for janitor recovery of orphaned worker claims older than p_older_than_seconds. Batched + SKIP LOCKED with p_limit (max 512). Returns the count of jobs requeued in this call.';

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

ALTER FUNCTION mc.service_retry_failed_build(p_build_id text, p_reset_attempts boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_retry_failed_build(p_build_id text, p_reset_attempts boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_retry_failed_build(p_build_id text, p_reset_attempts boolean) TO service_role;

CREATE OR REPLACE FUNCTION public.proxy_service_retry_failed_build(p_build_id text, p_reset_attempts boolean DEFAULT false)
 RETURNS boolean
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    RETURN mc.service_retry_failed_build(p_build_id, p_reset_attempts);
END;
$function$;

ALTER FUNCTION public.proxy_service_retry_failed_build(p_build_id text, p_reset_attempts boolean) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_service_retry_failed_build(p_build_id text, p_reset_attempts boolean) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_service_retry_failed_build(p_build_id text, p_reset_attempts boolean) IS
    'Service-role-only PostgREST bridge: re-queue a failed build. p_reset_attempts=true clears the retry counter (use for transient infrastructure failures); default keeps it so persistent poison stays excluded.';

CREATE OR REPLACE FUNCTION mc.service_list_failed_builds(p_limit integer DEFAULT 100, p_after_failed_at timestamp with time zone DEFAULT NULL::timestamp with time zone, p_after_build_id text DEFAULT NULL::text)
 RETURNS TABLE(build_id text, lot_id text, actor_user_id uuid, action_kind smallint, schematic_id text, apply_error text, failed_at timestamp with time zone, attempt_count integer)
 LANGUAGE sql
 STABLE SECURITY DEFINER ROWS 100
 SET search_path TO ''
AS $function$
    SELECT b.build_id, b.lot_id, b.actor_user_id, b.action_kind::SMALLINT,
           b.schematic_id, b.apply_error, b.failed_at, b.attempt_count
    FROM mc.lot_build_log b
    WHERE b.apply_state = 2
      AND (
          p_after_build_id IS NULL
          OR (
              p_after_failed_at IS NOT NULL
              AND (b.failed_at, b.build_id)
                  < (p_after_failed_at, p_after_build_id)
          )
      )
    ORDER BY b.failed_at DESC, b.build_id DESC
    LIMIT LEAST(GREATEST(COALESCE(p_limit, 100), 1), 500);
$function$;

ALTER FUNCTION mc.service_list_failed_builds(p_limit integer, p_after_failed_at timestamp with time zone, p_after_build_id text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_list_failed_builds(p_limit integer, p_after_failed_at timestamp with time zone, p_after_build_id text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_list_failed_builds(p_limit integer, p_after_failed_at timestamp with time zone, p_after_build_id text) TO service_role;

CREATE OR REPLACE FUNCTION public.proxy_service_list_failed_builds(p_limit integer DEFAULT 100, p_after_failed_at timestamp with time zone DEFAULT NULL::timestamp with time zone, p_after_build_id text DEFAULT NULL::text)
 RETURNS TABLE(build_id text, lot_id text, actor_user_id uuid, action_kind smallint, schematic_id text, apply_error text, failed_at timestamp with time zone, attempt_count integer)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 100
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    IF p_after_build_id IS NOT NULL AND p_after_failed_at IS NULL THEN
        RAISE EXCEPTION 'cursor must include after_failed_at and after_build_id together'
            USING ERRCODE = '22023';
    END IF;
    IF p_after_build_id IS NULL AND p_after_failed_at IS NOT NULL THEN
        RAISE EXCEPTION 'cursor must include after_failed_at and after_build_id together'
            USING ERRCODE = '22023';
    END IF;

    RETURN QUERY
    SELECT * FROM mc.service_list_failed_builds(p_limit, p_after_failed_at, p_after_build_id);
END;
$function$;

ALTER FUNCTION public.proxy_service_list_failed_builds(p_limit integer, p_after_failed_at timestamp with time zone, p_after_build_id text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_service_list_failed_builds(p_limit integer, p_after_failed_at timestamp with time zone, p_after_build_id text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_service_list_failed_builds(p_limit integer, p_after_failed_at timestamp with time zone, p_after_build_id text) IS
    'Service-role-only PostgREST bridge: keyset-paginated list of failed builds for ops dashboards. Uses idx_mc_lot_build_log_failed_recent.';

CREATE OR REPLACE FUNCTION mc.service_release_user_lots(p_user_id uuid, p_force boolean DEFAULT false)
 RETURNS TABLE(lot_id text, prior_state smallint)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_build_id TEXT;
    v_lot_ids  TEXT[];
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null' USING ERRCODE = '22004';
    END IF;

    -- Jobs before lots, the order in which a worker's report locks them.
    PERFORM 1
       FROM mc.lot_build_log b
       JOIN mc.lot l ON l.lot_id = b.lot_id
      WHERE l.owner_user_id = p_user_id
        AND b.apply_state IN (0, 3)
      ORDER BY b.build_id
        FOR UPDATE OF b;

    -- Waits out an order being placed on one of the lots, whose job only the
    -- statements below can see. An order that waits here finds no owner.
    SELECT COALESCE(array_agg(o.lot_id), '{}') INTO v_lot_ids
      FROM (SELECT l.lot_id
              FROM mc.lot l
             WHERE l.owner_user_id = p_user_id
             ORDER BY l.lot_id
               FOR UPDATE) o;

    IF NOT p_force AND EXISTS (
        SELECT 1
          FROM mc.lot_build_log b
         WHERE b.lot_id = ANY (v_lot_ids)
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
             WHERE b.lot_id = ANY (v_lot_ids)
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
         WHERE l.lot_id = ANY (v_lot_ids)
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

ALTER FUNCTION mc.service_release_user_lots(p_user_id uuid, p_force boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_release_user_lots(p_user_id uuid, p_force boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_release_user_lots(p_user_id uuid, p_force boolean) TO service_role;

CREATE OR REPLACE FUNCTION public.proxy_service_release_user_lots(p_user_id uuid, p_force boolean DEFAULT false)
 RETURNS TABLE(lot_id text, prior_state smallint)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY SELECT * FROM mc.service_release_user_lots(p_user_id, p_force);
END;
$function$;

ALTER FUNCTION public.proxy_service_release_user_lots(p_user_id uuid, p_force boolean) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_service_release_user_lots(p_user_id uuid, p_force boolean) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_service_release_user_lots(p_user_id uuid, p_force boolean) IS
    'Service-role-only: release all lots owned by p_user_id back to vacant. Required before auth.users delete because owner_user_id is ON DELETE RESTRICT.';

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

ALTER FUNCTION mc.service_repair_orphan_transitional(p_dry_run boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_repair_orphan_transitional(p_dry_run boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mc.service_repair_orphan_transitional(p_dry_run boolean) TO service_role;

CREATE OR REPLACE FUNCTION public.proxy_service_repair_orphan_transitional(p_dry_run boolean DEFAULT true)
 RETURNS TABLE(lot_id text, prior_state smallint, new_state smallint, latest_build_id text, latest_apply_state smallint, latest_failed_at timestamp with time zone, latest_apply_error text)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY SELECT * FROM mc.service_repair_orphan_transitional(p_dry_run);
END;
$function$;

ALTER FUNCTION public.proxy_service_repair_orphan_transitional(p_dry_run boolean) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_service_repair_orphan_transitional(p_dry_run boolean) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_service_repair_orphan_transitional(p_dry_run boolean) IS
    'Service-role-only: snap state IN (3, 4) lots without an active job back to settled. p_dry_run = TRUE returns the candidate list without writing.';

CREATE OR REPLACE FUNCTION public.proxy_service_get_lot(p_lot_id text)
 RETURNS TABLE(lot_id text, world text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, owner_user_id uuid, current_schematic_id text, state smallint, price_credits bigint, price_khash bigint, created_at timestamp with time zone, updated_at timestamp with time zone)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 1
 SET search_path TO ''
AS $function$
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'service_role required' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY SELECT * FROM mc.service_get_lot(p_lot_id);
END;
$function$;

ALTER FUNCTION public.proxy_service_get_lot(p_lot_id text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_service_get_lot(p_lot_id text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_service_get_lot(p_lot_id text) IS
    'Service-role-only primary-key lookup for a single lot. Use for detail views, worker diagnostics, and admin repair flows.';

CREATE OR REPLACE FUNCTION public.proxy_list_vacant_lots(p_world text, p_limit integer DEFAULT 256, p_after_chunk_x integer DEFAULT NULL::integer, p_after_chunk_z integer DEFAULT NULL::integer, p_after_lot_id text DEFAULT NULL::text)
 RETURNS TABLE(lot_id text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, price_credits bigint, price_khash bigint)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 256
 SET search_path TO ''
AS $function$
BEGIN
    IF p_world IS NULL OR btrim(p_world) = '' THEN
        RAISE EXCEPTION 'world cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_world !~ '^[a-z0-9_.-]+:[a-z0-9_/.-]+$' THEN
        RAISE EXCEPTION 'invalid world format' USING ERRCODE = '22023';
    END IF;
    IF p_after_lot_id IS NOT NULL
       AND (p_after_chunk_x IS NULL OR p_after_chunk_z IS NULL) THEN
        RAISE EXCEPTION 'cursor must include after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;
    IF p_after_lot_id IS NULL
       AND (p_after_chunk_x IS NOT NULL OR p_after_chunk_z IS NOT NULL) THEN
        RAISE EXCEPTION 'cursor must include after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;

    RETURN QUERY
    SELECT l.lot_id,
           l.chunk_x_min, l.chunk_x_max,
           l.chunk_z_min, l.chunk_z_max,
           l.block_x_min, l.block_x_max,
           l.block_z_min, l.block_z_max,
           l.chunk_area,
           l.anchor_y,
           l.price_credits,
           l.price_khash
    FROM mc.lot l
    WHERE l.state = 0
      AND l.world = p_world
      AND (
          p_after_lot_id IS NULL
          OR (l.chunk_x_min, l.chunk_z_min, l.lot_id)
             > (p_after_chunk_x, p_after_chunk_z, p_after_lot_id)
      )
    ORDER BY l.chunk_x_min, l.chunk_z_min, l.lot_id
    LIMIT LEAST(GREATEST(COALESCE(p_limit, 256), 1), 1024);
END;
$function$;

ALTER FUNCTION public.proxy_list_vacant_lots(p_world text, p_limit integer, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_list_vacant_lots(p_world text, p_limit integer, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_list_vacant_lots(p_world text, p_limit integer, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) IS
    'Hot-path: vacant lots in a world for the marketplace map. Hard-codes state=0 so idx_mc_lot_vacant_world_chunk_cursor is the only viable plan. Cursor pagination via (chunk_x, chunk_z, lot_id) of the last row from the prior page.';

CREATE OR REPLACE FUNCTION public.proxy_list_my_active_lots(p_world text, p_limit integer DEFAULT 256, p_after_chunk_x integer DEFAULT NULL::integer, p_after_chunk_z integer DEFAULT NULL::integer, p_after_lot_id text DEFAULT NULL::text)
 RETURNS TABLE(lot_id text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, state smallint, current_schematic_id text, price_credits bigint, price_khash bigint)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 256
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID := auth.uid();
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'not authenticated' USING ERRCODE = '42501';
    END IF;
    IF p_world IS NULL OR btrim(p_world) = '' THEN
        RAISE EXCEPTION 'world cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_world !~ '^[a-z0-9_.-]+:[a-z0-9_/.-]+$' THEN
        RAISE EXCEPTION 'invalid world format' USING ERRCODE = '22023';
    END IF;
    IF p_after_lot_id IS NOT NULL
       AND (p_after_chunk_x IS NULL OR p_after_chunk_z IS NULL) THEN
        RAISE EXCEPTION 'cursor must include after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;
    IF p_after_lot_id IS NULL
       AND (p_after_chunk_x IS NOT NULL OR p_after_chunk_z IS NOT NULL) THEN
        RAISE EXCEPTION 'cursor must include after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;

    RETURN QUERY
    SELECT l.lot_id,
           l.chunk_x_min, l.chunk_x_max,
           l.chunk_z_min, l.chunk_z_max,
           l.block_x_min, l.block_x_max,
           l.block_z_min, l.block_z_max,
           l.chunk_area,
           l.anchor_y,
           l.state::SMALLINT,
           l.current_schematic_id,
           l.price_credits,
           l.price_khash
    FROM mc.lot l
    WHERE l.owner_user_id = v_uid
      AND l.state IN (1, 2)
      AND l.world = p_world
      AND (
          p_after_lot_id IS NULL
          OR (l.chunk_x_min, l.chunk_z_min, l.lot_id)
             > (p_after_chunk_x, p_after_chunk_z, p_after_lot_id)
      )
    ORDER BY l.chunk_x_min, l.chunk_z_min, l.lot_id
    LIMIT LEAST(GREATEST(COALESCE(p_limit, 256), 1), 1024);
END;
$function$;

ALTER FUNCTION public.proxy_list_my_active_lots(p_world text, p_limit integer, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_list_my_active_lots(p_world text, p_limit integer, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_list_my_active_lots(p_world text, p_limit integer, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) IS
    'Hot-path: caller-owned active lots (state IN (1, 2)) in a world. Hard-codes owner = auth.uid() and the state set so idx_mc_lot_owner_active_world_chunk_cursor is the only viable plan.';

CREATE OR REPLACE FUNCTION public.proxy_list_my_transitional_lots(p_world text, p_limit integer DEFAULT 256, p_after_chunk_x integer DEFAULT NULL::integer, p_after_chunk_z integer DEFAULT NULL::integer, p_after_lot_id text DEFAULT NULL::text)
 RETURNS TABLE(lot_id text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, state smallint, current_schematic_id text, price_credits bigint, price_khash bigint)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 256
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID := auth.uid();
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'not authenticated' USING ERRCODE = '42501';
    END IF;
    IF p_world IS NULL OR btrim(p_world) = '' THEN
        RAISE EXCEPTION 'world cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_world !~ '^[a-z0-9_.-]+:[a-z0-9_/.-]+$' THEN
        RAISE EXCEPTION 'invalid world format' USING ERRCODE = '22023';
    END IF;
    IF p_after_lot_id IS NOT NULL
       AND (p_after_chunk_x IS NULL OR p_after_chunk_z IS NULL) THEN
        RAISE EXCEPTION 'cursor must include after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;
    IF p_after_lot_id IS NULL
       AND (p_after_chunk_x IS NOT NULL OR p_after_chunk_z IS NOT NULL) THEN
        RAISE EXCEPTION 'cursor must include after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;

    RETURN QUERY
    SELECT l.lot_id,
           l.chunk_x_min, l.chunk_x_max,
           l.chunk_z_min, l.chunk_z_max,
           l.block_x_min, l.block_x_max,
           l.block_z_min, l.block_z_max,
           l.chunk_area, l.anchor_y,
           l.state::SMALLINT, l.current_schematic_id,
           l.price_credits, l.price_khash
    FROM mc.lot l
    WHERE l.owner_user_id = v_uid
      AND l.state IN (3, 4)
      AND l.world = p_world
      AND (
          p_after_lot_id IS NULL
          OR (l.chunk_x_min, l.chunk_z_min, l.lot_id)
             > (p_after_chunk_x, p_after_chunk_z, p_after_lot_id)
      )
    ORDER BY l.chunk_x_min, l.chunk_z_min, l.lot_id
    LIMIT LEAST(GREATEST(COALESCE(p_limit, 256), 1), 1024);
END;
$function$;

ALTER FUNCTION public.proxy_list_my_transitional_lots(p_world text, p_limit integer, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_list_my_transitional_lots(p_world text, p_limit integer, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_list_my_transitional_lots(p_world text, p_limit integer, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) IS
    'Hot-path companion to proxy_list_my_active_lots for the in-progress dashboard view (state IN (3, 4)). Pins to idx_mc_lot_owner_transitional_world_chunk_cursor. Surfaces block-space bounds for direct map rendering.';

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

CREATE OR REPLACE FUNCTION public.proxy_lot_builds_open()
 RETURNS boolean
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
    SELECT mc.lot_builds_open();
$function$;

ALTER FUNCTION public.proxy_lot_builds_open() OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_lot_builds_open() FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_lot_builds_open() IS
    'Whether a lot build can be ordered now, for the lots page.';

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

CREATE OR REPLACE FUNCTION public.proxy_list_lots_public(p_world text DEFAULT NULL::text, p_state smallint DEFAULT NULL::smallint, p_only_mine boolean DEFAULT false, p_limit integer DEFAULT 256, p_offset integer DEFAULT 0, p_after_world text DEFAULT NULL::text, p_after_chunk_x integer DEFAULT NULL::integer, p_after_chunk_z integer DEFAULT NULL::integer, p_after_lot_id text DEFAULT NULL::text)
 RETURNS TABLE(lot_id text, world text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, is_owned boolean, is_owned_by_me boolean, current_schematic_id text, state smallint, price_credits bigint, price_khash bigint)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 256
 SET search_path TO ''
AS $function$
BEGIN
    IF p_after_lot_id IS NOT NULL
       AND (p_after_world IS NULL
            OR p_after_chunk_x IS NULL
            OR p_after_chunk_z IS NULL) THEN
        RAISE EXCEPTION 'cursor must include after_world, after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;
    IF p_after_lot_id IS NULL
       AND (p_after_world IS NOT NULL
            OR p_after_chunk_x IS NOT NULL
            OR p_after_chunk_z IS NOT NULL) THEN
        RAISE EXCEPTION 'cursor must include after_world, after_chunk_x, after_chunk_z, and after_lot_id together'
            USING ERRCODE = '22023';
    END IF;

    RETURN QUERY
    SELECT r.lot_id, r.world,
           r.chunk_x_min, r.chunk_x_max,
           r.chunk_z_min, r.chunk_z_max,
           r.block_x_min, r.block_x_max,
           r.block_z_min, r.block_z_max,
           r.chunk_area, r.anchor_y,
           (r.owner_user_id IS NOT NULL) AS is_owned,
           r.is_owned_by_me,
           r.current_schematic_id, r.state,
           r.price_credits, r.price_khash
    FROM mc.proxy_list_lots(
        p_world, p_state, p_only_mine, p_limit, p_offset,
        p_after_world, p_after_chunk_x, p_after_chunk_z, p_after_lot_id) r;
END;
$function$;

ALTER FUNCTION public.proxy_list_lots_public(p_world text, p_state smallint, p_only_mine boolean, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_list_lots_public(p_world text, p_state smallint, p_only_mine boolean, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_list_lots_public(p_world text, p_state smallint, p_only_mine boolean, p_limit integer, p_offset integer, p_after_world text, p_after_chunk_x integer, p_after_chunk_z integer, p_after_lot_id text) IS
    'Admin/debug/compat-only. Generic lot listing fallback that does not pin a partial INCLUDE index, so heap fetches dominate on hot paths. Prefer the dedicated hot-path wrappers (proxy_list_vacant_lots / proxy_list_my_active_lots / proxy_list_my_transitional_lots) in app code. Replaces owner_user_id with is_owned + is_owned_by_me so it never leaks third-party UUIDs.';

CREATE OR REPLACE FUNCTION public.proxy_list_lots_in_viewport(p_world text, p_min_chunk_x integer, p_max_chunk_x integer, p_min_chunk_z integer, p_max_chunk_z integer, p_state smallint DEFAULT NULL::smallint, p_limit integer DEFAULT 1000)
 RETURNS TABLE(lot_id text, chunk_x_min integer, chunk_x_max integer, chunk_z_min integer, chunk_z_max integer, block_x_min integer, block_x_max integer, block_z_min integer, block_z_max integer, chunk_area integer, anchor_y smallint, is_owned boolean, is_owned_by_me boolean, current_schematic_id text, state smallint, price_credits bigint, price_khash bigint)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID := auth.uid();
BEGIN
    IF p_world IS NULL OR btrim(p_world) = '' THEN
        RAISE EXCEPTION 'world cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_world !~ '^[a-z0-9_.-]+:[a-z0-9_/.-]+$' THEN
        RAISE EXCEPTION 'invalid world format' USING ERRCODE = '22023';
    END IF;
    IF p_min_chunk_x IS NULL OR p_max_chunk_x IS NULL
       OR p_min_chunk_z IS NULL OR p_max_chunk_z IS NULL THEN
        RAISE EXCEPTION 'viewport bounds cannot be null' USING ERRCODE = '22004';
    END IF;
    IF p_max_chunk_x < p_min_chunk_x OR p_max_chunk_z < p_min_chunk_z THEN
        RAISE EXCEPTION 'viewport max must be >= min' USING ERRCODE = '22023';
    END IF;
    -- Guard against int4 overflow on (p_max_chunk_* + 1) when building
    -- the int4range below. INT32_MAX = 2147483647.
    IF p_max_chunk_x >= 2147483647 OR p_max_chunk_z >= 2147483647 THEN
        RAISE EXCEPTION 'viewport max is too large' USING ERRCODE = '22023';
    END IF;
    IF (p_max_chunk_x::bigint - p_min_chunk_x::bigint + 1) > 4096
       OR (p_max_chunk_z::bigint - p_min_chunk_z::bigint + 1) > 4096 THEN
        RAISE EXCEPTION 'viewport too large (max 4096 chunks per axis)'
            USING ERRCODE = '22023';
    END IF;

    RETURN QUERY
    SELECT l.lot_id,
           l.chunk_x_min, l.chunk_x_max,
           l.chunk_z_min, l.chunk_z_max,
           l.block_x_min, l.block_x_max,
           l.block_z_min, l.block_z_max,
           l.chunk_area, l.anchor_y,
           (l.owner_user_id IS NOT NULL) AS is_owned,
           (l.owner_user_id IS NOT NULL AND l.owner_user_id = v_uid) AS is_owned_by_me,
           l.current_schematic_id, l.state::SMALLINT,
           l.price_credits, l.price_khash
    FROM mc.lot l
    WHERE l.world = p_world
      AND l.chunk_x_range && int4range(p_min_chunk_x, p_max_chunk_x + 1, '[)')
      AND l.chunk_z_range && int4range(p_min_chunk_z, p_max_chunk_z + 1, '[)')
      AND (p_state IS NULL OR l.state = p_state)
    ORDER BY l.chunk_x_min, l.chunk_z_min, l.lot_id
    -- Cap at 2000: SQL handles more, but PostgREST JSON serialization
    -- and frontend rendering become the actual bottleneck past ~2k rows.
    -- Bulk exports run as service_role through service_list_lots.
    LIMIT LEAST(GREATEST(COALESCE(p_limit, 1000), 1), 2000);
END;
$function$;

ALTER FUNCTION public.proxy_list_lots_in_viewport(p_world text, p_min_chunk_x integer, p_max_chunk_x integer, p_min_chunk_z integer, p_max_chunk_z integer, p_state smallint, p_limit integer) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_list_lots_in_viewport(p_world text, p_min_chunk_x integer, p_max_chunk_x integer, p_min_chunk_z integer, p_max_chunk_z integer, p_state smallint, p_limit integer) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_list_lots_in_viewport(p_world text, p_min_chunk_x integer, p_max_chunk_x integer, p_min_chunk_z integer, p_max_chunk_z integer, p_state smallint, p_limit integer) IS
    'Viewport-bounded lot list for the dashboard map. Returns lots whose chunk range overlaps the (p_min_chunk_x..p_max_chunk_x, p_min_chunk_z..p_max_chunk_z) bbox in p_world. Fed by the GIST EXCLUDE index already created on (world, chunk_x_range, chunk_z_range). Owner UUIDs replaced with is_owned + is_owned_by_me.';

CREATE TRIGGER trg_mc_lot_updated_at BEFORE UPDATE ON mc.lot FOR EACH ROW EXECUTE FUNCTION mc.trg_lot_updated_at();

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

ALTER TABLE mc.schematic ENABLE ROW LEVEL SECURITY;
ALTER TABLE mc.schematic FORCE ROW LEVEL SECURITY;
ALTER TABLE mc.lot ENABLE ROW LEVEL SECURITY;
ALTER TABLE mc.lot FORCE ROW LEVEL SECURITY;
ALTER TABLE mc.lot_purchase ENABLE ROW LEVEL SECURITY;
ALTER TABLE mc.lot_purchase FORCE ROW LEVEL SECURITY;
ALTER TABLE mc.lot_build_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE mc.lot_build_log FORCE ROW LEVEL SECURITY;

CREATE INDEX IF NOT EXISTS lot_build_log_schematic_id_before_fkey_idx ON mc.lot_build_log (schematic_id_before);

COMMIT;

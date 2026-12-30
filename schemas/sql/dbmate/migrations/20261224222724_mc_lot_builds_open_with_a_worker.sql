-- migrate:up

-- A lot build can be ordered only while a worker asks for builds, and a lot
-- release waits out an order being placed on the same lot (#567).
-- Mirror: schemas/sql/schema/mc/mc_lot.sql and mc_lot_rpcs.sql.

CREATE TABLE IF NOT EXISTS mc.lot_build_worker_seen (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    worker_id TEXT NOT NULL,
    seen_at   TIMESTAMPTZ NOT NULL
);
ALTER TABLE mc.lot_build_worker_seen OWNER TO postgres;
REVOKE ALL ON TABLE mc.lot_build_worker_seen FROM PUBLIC, anon, authenticated, service_role;
ALTER TABLE mc.lot_build_worker_seen ENABLE ROW LEVEL SECURITY;
ALTER TABLE mc.lot_build_worker_seen FORCE ROW LEVEL SECURITY;
COMMENT ON TABLE mc.lot_build_worker_seen IS
    'One row: the worker that last asked for lot builds, and when. Written by service_claim_pending_builds, read by lot_builds_open.';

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

-- migrate:down

DROP FUNCTION IF EXISTS public.proxy_lot_builds_open();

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

DROP FUNCTION IF EXISTS mc.lot_builds_open();
DROP TABLE IF EXISTS mc.lot_build_worker_seen;

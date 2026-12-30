-- migrate:up

-- The staff dispute queue behind /api/v1/contracts/staff/disputes, and the
-- pg_cron sweep that escalates disputes past dispute_deadline.
-- Mirror: schemas/sql/schema/wallet/wallet_contracts.sql.

-- Disputes staff may decide, oldest first: escalated, past dispute_deadline,
-- or with a revoked arbiter. Staff with USER_VIEW (0x400) or USER_MANAGE.
CREATE OR REPLACE FUNCTION wallet.service_contract_dispute_queue(
    p_actor_id UUID,
    p_limit    INTEGER DEFAULT 25
)
RETURNS SETOF JSONB
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    IF p_actor_id IS NULL THEN
        RAISE EXCEPTION 'actor_id is required' USING ERRCODE = '22004';
    END IF;
    IF NOT wallet.contract_staff_can(p_actor_id, x'00000c00'::int) THEN
        RAISE EXCEPTION 'staff permission required' USING ERRCODE = 'P2003';
    END IF;
    RETURN QUERY
    SELECT wallet.contract_json(c.id)
      FROM wallet.contract c
     WHERE c.status = 'disputed'
       AND (c.escalated_at IS NOT NULL
            OR c.dispute_deadline <= statement_timestamp()
            OR NOT wallet.contract_arbiter_eligible(c.arbiter_id))
     ORDER BY c.dispute_opened_at, c.id
     LIMIT LEAST(GREATEST(COALESCE(p_limit, 25), 1), 100);
END;
$$;

ALTER FUNCTION wallet.service_contract_dispute_queue(UUID, INTEGER) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.service_contract_dispute_queue(UUID, INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION wallet.service_contract_dispute_queue(UUID, INTEGER) TO service_role;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
          FROM cron.job WHERE jobname = 'contract-expire-disputes';
        PERFORM cron.schedule(
            'contract-expire-disputes',
            '*/15 * * * *',
            $cron$SELECT wallet.service_contract_expire_disputes(100);$cron$
        );
    ELSE
        RAISE NOTICE 'pg_cron not installed; skipping contract-expire-disputes schedule registration';
    END IF;
END;
$$;

-- migrate:down

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
          FROM cron.job WHERE jobname = 'contract-expire-disputes';
    END IF;
END;
$$;

DROP FUNCTION IF EXISTS wallet.service_contract_dispute_queue(UUID, INTEGER);

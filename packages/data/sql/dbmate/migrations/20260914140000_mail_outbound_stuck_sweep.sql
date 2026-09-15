-- migrate:up

-- SWEEP OUTBOUND ROWS THE SENDER NEVER FINISHED
--
-- Sending is three steps that are not one transaction:
--
--   1. herbmail_outbound_prepare  -> inserts the row as 'queued'
--   2. the service relays over SMTP
--   3. herbmail_outbound_mark     -> 'sent' or 'failed'
--
-- If the pod dies between 2 and 3 -- eviction, OOM, a rollout, a relay that
-- outlives the request timeout -- the row stays 'queued' with nothing left
-- alive that intends to finish it. Two consequences, both small and both real:
-- mail.outbound_daily_cap counts 'queued' alongside 'sent', so the row spends
-- one of the sender's 20 for the 24 hours it takes to roll out of the window;
-- and the message sits in their mailbox claiming to be on its way forever.
--
-- ON HONESTY: a row abandoned after step 2 may well have been delivered -- the
-- relay is what we lost the answer to, not necessarily the delivery. There is
-- no status that says "we do not know", and adding one means widening a CHECK
-- constraint every reader already understands. 'failed' with an error that says
-- so is the least misleading option available: it is the one that prompts the
-- sender to look, and an unsent message wrongly marked delivered is worse than
-- a delivered one wrongly marked failed.
--
-- Scheduled with pg_cron in this migration, following
-- 20260514051116_wallet_coupon_expiry_sweep. No external manifest, nothing to
-- deploy, and no new credential -- which is why this is not a Windmill job.

CREATE OR REPLACE FUNCTION mail.sweep_stuck_outbound(
    p_older_than interval DEFAULT interval '15 minutes'
)
RETURNS bigint
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    -- transaction_timestamp() so the cutoff matches the transaction's
    -- consistent time rather than drifting across a long sweep.
    v_now    timestamptz := transaction_timestamp();
    v_cutoff timestamptz := v_now - greatest(p_older_than, interval '1 minute');
    v_count  bigint;
BEGIN
    WITH stuck AS (
        UPDATE mail.messages
           SET status = 'failed',
               error  = 'delivery outcome unknown: the sender recorded no result'
         WHERE direction = 'out'
           AND status = 'queued'
           AND received_at < v_cutoff
        RETURNING id
    )
    SELECT count(*) INTO v_count FROM stuck;

    IF v_count > 0 THEN
        RAISE LOG 'mail.sweep_stuck_outbound: % row(s) older than %', v_count, v_cutoff;
    END IF;

    RETURN v_count;
END;
$$;

-- Idempotent by construction: the WHERE clause excludes anything no longer
-- 'queued', so a second run finds nothing. Safe under concurrent callers at
-- READ COMMITTED -- the second waits on the first's locks, then re-checks the
-- predicate and skips the rows it already moved.

ALTER FUNCTION mail.sweep_stuck_outbound(interval) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.sweep_stuck_outbound(interval)
    FROM PUBLIC, anon, authenticated, service_role;
-- pg_cron runs a job as the role that called cron.schedule(). dbmate connects
-- as postgres, so the job runs as postgres; the grant is implicit for a
-- superuser but stated to document the contract.
GRANT EXECUTE ON FUNCTION mail.sweep_stuck_outbound(interval) TO postgres;

COMMENT ON FUNCTION mail.sweep_stuck_outbound(interval) IS
    'Fails outbound rows left queued past the cutoff because the sender died between relaying and recording the result. Returns the row count. Idempotent; safe to call from a cron loop. Floors the interval at 1 minute so a mistaken call cannot fail in-flight sends.';

-- Supports the sweep's predicate. Partial, so it stays small as sent/failed
-- rows accumulate -- the queued set is meant to be nearly empty.
CREATE INDEX IF NOT EXISTS messages_outbound_queued_received_idx
    ON mail.messages (received_at)
    WHERE direction = 'out' AND status = 'queued';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        -- Drop any prior instance of the job name so re-running cannot
        -- accumulate duplicates.
        PERFORM cron.unschedule(jobid)
          FROM cron.job
         WHERE jobname = 'mail-sweep-stuck-outbound';
        PERFORM cron.schedule(
            'mail-sweep-stuck-outbound',
            '*/5 * * * *',
            $cron$SELECT mail.sweep_stuck_outbound();$cron$
        );
    ELSE
        RAISE NOTICE 'pg_cron not installed; skipping mail-sweep-stuck-outbound schedule registration';
    END IF;
END;
$$;

-- migrate:down

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
          FROM cron.job
         WHERE jobname = 'mail-sweep-stuck-outbound';
    END IF;
END;
$$;

DROP INDEX IF EXISTS mail.messages_outbound_queued_received_idx;
DROP FUNCTION IF EXISTS mail.sweep_stuck_outbound(interval);

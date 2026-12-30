-- migrate:up

-- The delivery log a user sees under one of their endpoints (#39). Ids,
-- type, status and times only: no payload, url, secret or error text.
CREATE OR REPLACE FUNCTION public.kbve_webhook_deliveries(p_endpoint uuid, p_limit integer DEFAULT 20)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    RETURN COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
                   'id',              r.id,
                   'event_id',        r.event_id,
                   'type',            r.type,
                   'created_at',      r.created_at,
                   'status',          r.status,
                   'attempt',         r.attempt,
                   'next_at',         r.next_at,
                   'response_status', r.response_status
               ) ORDER BY r.created_at DESC, r.id)
          FROM (
              SELECT d.id, d.event_id, o.type, o.created_at, d.status, d.attempt, d.next_at, d.response_status
                FROM events.deliveries d
                JOIN events.endpoints e ON e.id = d.endpoint_id
                JOIN events.outbox o ON o.id = d.event_id
               WHERE e.id = p_endpoint
                 AND e.user_id = v_uid
               ORDER BY o.created_at DESC, d.id
               LIMIT least(greatest(coalesce(p_limit, 20), 1), 100)
          ) r
    ), '[]'::jsonb);
END;
$$;

ALTER FUNCTION public.kbve_webhook_deliveries(uuid, integer) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.kbve_webhook_deliveries(uuid, integer) FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.kbve_webhook_deliveries(uuid, integer) TO authenticated;

-- migrate:down

DROP FUNCTION IF EXISTS public.kbve_webhook_deliveries(uuid, integer);

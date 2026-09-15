-- migrate:up

-- BOUND THE FAN-OUT OF A SINGLE INGEST CALL
--
-- stalwart_ingest takes p_recipients as an unbounded text[] and inserts one
-- mail.messages row per accepted address. Inbound mail has no per-user cap --
-- the daily cap governs sending, not receiving -- so one SMTP transaction that
-- names every local user turns a single message into as many rows as there are
-- accounts, body included. RCPT TO is cheap for the sender and the fan-out is
-- ours to pay for.
--
-- What is already in place, and what is not: the recipient pattern is pinned to
-- ^[a-z0-9_-]{3,63}@herbmail\.com$ and the username has to resolve, so this is
-- not about reaching addresses that do not exist or belong to another domain.
-- It is only about how many real mailboxes one call may write to at once.
--
-- The cap is deliberately well above anything legitimate: normal mail names one
-- or two local recipients. Anything past the cap is returned in `rejected`,
-- which is the same answer the function already gives for an unknown user, so
-- Stalwart reports it to the sending MTA rather than dropping it silently.
--
-- The existing implementation is moved with ALTER FUNCTION ... SET SCHEMA
-- rather than restated, so the body five earlier migrations arrived at is
-- carried over exactly. It lands in `mail`, which PGRST_DB_SCHEMAS does not
-- expose, and the public name is reused for the wrapper.

CREATE OR REPLACE FUNCTION mail.ingest_recipient_cap()
RETURNS integer
LANGUAGE sql
IMMUTABLE
AS $$ SELECT 25 $$;

ALTER FUNCTION mail.ingest_recipient_cap() OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.ingest_recipient_cap() FROM PUBLIC, anon, authenticated;

ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) SET SCHEMA mail;
ALTER FUNCTION mail.stalwart_ingest(text, text[], text, text, jsonb) RENAME TO ingest;

-- The moved implementation is reachable only from the wrapper below, which is
-- a definer owned by postgres. No PostgREST role needs it.
REVOKE ALL ON FUNCTION mail.ingest(text, text[], text, text, jsonb)
    FROM PUBLIC, anon, authenticated, service_role;

CREATE OR REPLACE FUNCTION public.stalwart_ingest(
    p_from       text,
    p_recipients text[],
    p_subject    text DEFAULT NULL,
    p_body       text DEFAULT NULL,
    p_headers    jsonb DEFAULT '[]'::jsonb
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '10s'
AS $$
DECLARE
    v_cap      integer := mail.ingest_recipient_cap();
    v_all      text[]  := coalesce(p_recipients, '{}');
    v_kept     text[];
    v_overflow text[];
    v_result   jsonb;
BEGIN
    IF array_length(v_all, 1) IS NULL OR array_length(v_all, 1) <= v_cap THEN
        RETURN mail.ingest(p_from, v_all, p_subject, p_body, p_headers);
    END IF;

    -- Deterministic split: the first v_cap addresses as the envelope ordered
    -- them, the rest refused. Not a sample -- a sender must not be able to
    -- shuffle their way into a different outcome on a retry.
    v_kept     := v_all[1:v_cap];
    v_overflow := v_all[v_cap + 1 : array_length(v_all, 1)];

    RAISE LOG 'mail.stalwart_ingest: capped % recipients at %',
              array_length(v_all, 1), v_cap;

    v_result := mail.ingest(p_from, v_kept, p_subject, p_body, p_headers);

    RETURN jsonb_set(
        v_result,
        '{rejected}',
        coalesce(v_result -> 'rejected', '[]'::jsonb) || to_jsonb(v_overflow)
    );
END;
$$;

ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb)
    TO service_role;

COMMENT ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) IS
    'Stalwart MTA hook ingest. Caps how many mailboxes one call may write to at mail.ingest_recipient_cap(); addresses past the cap come back in rejected, the same answer an unknown user gets. service_role only.';

DO $$
BEGIN
    IF NOT has_function_privilege('service_role',
            'public.stalwart_ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'stalwart_ingest must stay callable by service_role';
    END IF;
    IF has_function_privilege('service_role',
            'mail.ingest(text, text[], text, text, jsonb)', 'EXECUTE')
       OR has_function_privilege('anon',
            'mail.ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'the moved ingest implementation must not be reachable from PostgREST';
    END IF;
    -- postgres owns and executes both; without this the definer cannot write,
    -- which is the regression 20260914130000 exists to prevent recurring.
    IF NOT has_table_privilege('postgres', 'mail.messages', 'INSERT') THEN
        RAISE EXCEPTION 'postgres must be able to insert into mail.messages';
    END IF;
END;
$$;

-- migrate:down

DROP FUNCTION IF EXISTS public.stalwart_ingest(text, text[], text, text, jsonb);
ALTER FUNCTION mail.ingest(text, text[], text, text, jsonb) RENAME TO stalwart_ingest;
ALTER FUNCTION mail.stalwart_ingest(text, text[], text, text, jsonb) SET SCHEMA public;
GRANT EXECUTE ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) TO service_role;
DROP FUNCTION IF EXISTS mail.ingest_recipient_cap();

-- migrate:up

-- A REDELIVERED MESSAGE LANDS ONCE
--
-- Stalwart retries a hook call it did not get an answer to. If the ingest
-- committed and the answer was lost -- services/mail's client timeout, the
-- route's own timeout, a pod restart between the two -- the retry inserted the
-- whole message again, once per recipient. The same goes for anything holding
-- the hook bearer replaying a call it saw.
--
-- A recipient whose mailbox already holds this Message-ID is now counted as
-- accepted without a second row: accepted, so Stalwart discards rather than
-- tempfailing forever. The check and the insert are serialised on the
-- Message-ID with a transaction advisory lock, so two retries racing each other
-- cannot both find nothing and both insert.
--
-- A message without a usable Message-ID is not deduplicated; there is nothing
-- to key it on, and refusing it would lose mail. Messages_user_message_id_idx
-- (user_id, message_id) already serves the lookup.
--
-- Only the public wrapper changes. mail.ingest, the implementation behind it,
-- is untouched.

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
    v_n        integer := coalesce(array_length(coalesce(p_recipients, '{}'), 1), 0);
    v_kept     text[];
    v_overflow text[]  := '{}';
    v_fresh    text[];
    v_stored   text[]  := '{}';
    v_msg_id   text;
    v_result   jsonb;
BEGIN
    IF v_n > v_cap THEN
        -- Deterministic split: the first v_cap addresses as the envelope
        -- ordered them, the rest refused, so a retry refuses the same ones.
        v_kept     := v_all[1:v_cap];
        v_overflow := v_all[v_cap + 1 : v_n];
        RAISE LOG 'mail.stalwart_ingest: capped % recipients at %', v_n, v_cap;
    ELSE
        v_kept := v_all;
    END IF;
    v_fresh := v_kept;

    v_msg_id := mail.clean_message_id(mail.header_value(
        CASE WHEN jsonb_typeof(p_headers) = 'array' THEN p_headers ELSE '[]'::jsonb END,
        'message-id'));

    IF v_msg_id IS NOT NULL AND array_length(v_kept, 1) IS NOT NULL THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('mail.stalwart_ingest:' || v_msg_id, 0));

        SELECT coalesce(array_agg(r.rcpt ORDER BY r.ord) FILTER (WHERE NOT r.stored), '{}'),
               coalesce(array_agg(r.rcpt ORDER BY r.ord) FILTER (WHERE r.stored), '{}')
          INTO v_fresh, v_stored
          FROM (
              SELECT k.rcpt, k.ord,
                     EXISTS (
                         SELECT 1
                           FROM profile.username AS u
                           JOIN mail.messages AS m
                             ON m.user_id = u.user_id
                            AND m.message_id = v_msg_id
                            AND m.direction = 'in'
                          WHERE u.username || '@herbmail.com' = lower(btrim(coalesce(k.rcpt, '')))
                     ) AS stored
                FROM unnest(v_kept) WITH ORDINALITY AS k(rcpt, ord)
          ) AS r;

        IF array_length(v_stored, 1) IS NOT NULL THEN
            RAISE LOG 'mail.stalwart_ingest: % already holds %', v_stored, v_msg_id;
        END IF;
    END IF;

    v_result := mail.ingest(p_from, v_fresh, p_subject, p_body, p_headers);

    RETURN jsonb_build_object(
        'accepted', coalesce(v_result -> 'accepted', '[]'::jsonb) || to_jsonb(v_stored),
        'rejected', coalesce(v_result -> 'rejected', '[]'::jsonb) || to_jsonb(v_overflow)
    );
END;
$$;

ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb)
    TO service_role;

COMMENT ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) IS
    'Stalwart MTA hook ingest. Caps how many mailboxes one call may write to at mail.ingest_recipient_cap(); addresses past the cap come back in rejected. A recipient already holding this Message-ID is accepted without a second row, so a redelivery lands once. service_role only.';

DO $$
BEGIN
    IF NOT has_function_privilege('service_role',
            'public.stalwart_ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'stalwart_ingest must stay callable by service_role';
    END IF;
    IF has_function_privilege('service_role',
            'mail.ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'the ingest implementation must not be reachable from PostgREST';
    END IF;
END;
$$;

-- migrate:down

-- The wrapper as 20260915090000 left it.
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

COMMENT ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) IS
    'Stalwart MTA hook ingest. Caps how many mailboxes one call may write to at mail.ingest_recipient_cap(); addresses past the cap come back in rejected, the same answer an unknown user gets. service_role only.';

-- migrate:up

-- The hook's SPF result for the envelope sender, so the reply-only rule can
-- trust only verified senders (#136 item 3). Defaults to false, so a caller
-- that does not pass it yet still lands mail.
ALTER TABLE mail.messages ADD COLUMN from_verified boolean NOT NULL DEFAULT false;

DROP FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb);
DROP FUNCTION mail.ingest(text, text[], text, text, jsonb);

CREATE OR REPLACE FUNCTION mail.ingest(p_from text, p_recipients text[], p_subject text DEFAULT NULL::text, p_body text DEFAULT NULL::text, p_headers jsonb DEFAULT '[]'::jsonb, p_sender_verified boolean DEFAULT false)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '10s'
AS $function$
DECLARE
    v_from      text := lower(btrim(coalesce(p_from, '')));
    v_rcpt      text;
    v_addr      text;
    v_user_id   uuid;
    v_subject   text;
    v_headers   jsonb;
    v_msg_id    text;
    v_reply_to  text;
    v_accepted  text[] := '{}';
    v_rejected  text[] := '{}';
BEGIN
    v_headers := CASE WHEN jsonb_typeof(p_headers) = 'array' THEN p_headers ELSE '[]'::jsonb END;
    v_subject := left(regexp_replace(coalesce(p_subject, ''), '[\x01-\x1F\x7F]+', ' ', 'g'), 998);
    v_msg_id   := mail.clean_message_id(mail.header_value(v_headers, 'message-id'));
    v_reply_to := mail.parent_message_id(v_headers);

    FOREACH v_rcpt IN ARRAY coalesce(p_recipients, '{}') LOOP
        v_addr := lower(btrim(coalesce(v_rcpt, '')));
        IF v_addr !~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
            v_rejected := array_append(v_rejected, v_rcpt);
            CONTINUE;
        END IF;
        SELECT u.user_id INTO v_user_id
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_addr;
        IF v_user_id IS NULL THEN
            v_rejected := array_append(v_rejected, v_rcpt);
            CONTINUE;
        END IF;
        INSERT INTO mail.messages (user_id, via, direction, from_addr, from_user_id,
                                   subject, body, headers, message_id, in_reply_to,
                                   from_verified)
        VALUES (v_user_id, 'smtp', 'in', v_from, NULL,
                v_subject, p_body, v_headers, v_msg_id, v_reply_to,
                coalesce(p_sender_verified, false));
        v_accepted := array_append(v_accepted, v_rcpt);
    END LOOP;

    RETURN jsonb_build_object(
        'accepted', to_jsonb(v_accepted),
        'rejected', to_jsonb(v_rejected)
    );
END;
$function$;

CREATE OR REPLACE FUNCTION public.stalwart_ingest(p_from text, p_recipients text[], p_subject text DEFAULT NULL::text, p_body text DEFAULT NULL::text, p_headers jsonb DEFAULT '[]'::jsonb, p_sender_verified boolean DEFAULT false)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '10s'
AS $function$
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

    v_result := mail.ingest(p_from, v_fresh, p_subject, p_body, p_headers, p_sender_verified);

    RETURN jsonb_build_object(
        'accepted', coalesce(v_result -> 'accepted', '[]'::jsonb) || to_jsonb(v_stored),
        'rejected', coalesce(v_result -> 'rejected', '[]'::jsonb) || to_jsonb(v_overflow)
    );
END;
$function$;

ALTER FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean) FROM PUBLIC, anon, authenticated, service_role;
COMMENT ON FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean) IS
    'Stalwart MTA hook ingest: resolves $username@herbmail.com recipients against profile.username and inserts one mail.messages row per accepted recipient. service_role only. p_sender_verified is the hook''s own SPF result for the envelope sender; the reply-only rule trusts only verified senders.';

ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean) TO service_role;
COMMENT ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean) IS
    'Stalwart MTA hook ingest. Caps how many mailboxes one call may write to at mail.ingest_recipient_cap(); addresses past the cap come back in rejected. A recipient already holding this Message-ID is accepted without a second row, so a redelivery lands once. service_role only. p_sender_verified is the hook''s own SPF result for the envelope sender; the reply-only rule trusts only verified senders.';

-- migrate:down

DROP FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean);
DROP FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean);

CREATE OR REPLACE FUNCTION mail.ingest(p_from text, p_recipients text[], p_subject text DEFAULT NULL::text, p_body text DEFAULT NULL::text, p_headers jsonb DEFAULT '[]'::jsonb)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '10s'
AS $function$
DECLARE
    v_from      text := lower(btrim(coalesce(p_from, '')));
    v_rcpt      text;
    v_addr      text;
    v_user_id   uuid;
    v_subject   text;
    v_headers   jsonb;
    v_msg_id    text;
    v_reply_to  text;
    v_accepted  text[] := '{}';
    v_rejected  text[] := '{}';
BEGIN
    v_headers := CASE WHEN jsonb_typeof(p_headers) = 'array' THEN p_headers ELSE '[]'::jsonb END;
    v_subject := left(regexp_replace(coalesce(p_subject, ''), '[\x01-\x1F\x7F]+', ' ', 'g'), 998);
    v_msg_id   := mail.clean_message_id(mail.header_value(v_headers, 'message-id'));
    v_reply_to := mail.parent_message_id(v_headers);

    FOREACH v_rcpt IN ARRAY coalesce(p_recipients, '{}') LOOP
        v_addr := lower(btrim(coalesce(v_rcpt, '')));
        IF v_addr !~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
            v_rejected := array_append(v_rejected, v_rcpt);
            CONTINUE;
        END IF;
        SELECT u.user_id INTO v_user_id
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_addr;
        IF v_user_id IS NULL THEN
            v_rejected := array_append(v_rejected, v_rcpt);
            CONTINUE;
        END IF;
        INSERT INTO mail.messages (user_id, via, direction, from_addr, from_user_id,
                                   subject, body, headers, message_id, in_reply_to)
        VALUES (v_user_id, 'smtp', 'in', v_from, NULL,
                v_subject, p_body, v_headers, v_msg_id, v_reply_to);
        v_accepted := array_append(v_accepted, v_rcpt);
    END LOOP;

    RETURN jsonb_build_object(
        'accepted', to_jsonb(v_accepted),
        'rejected', to_jsonb(v_rejected)
    );
END;
$function$;

CREATE OR REPLACE FUNCTION public.stalwart_ingest(p_from text, p_recipients text[], p_subject text DEFAULT NULL::text, p_body text DEFAULT NULL::text, p_headers jsonb DEFAULT '[]'::jsonb)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '10s'
AS $function$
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
$function$;

ALTER FUNCTION mail.ingest(text, text[], text, text, jsonb) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.ingest(text, text[], text, text, jsonb) FROM PUBLIC, anon, authenticated, service_role;
COMMENT ON FUNCTION mail.ingest(text, text[], text, text, jsonb) IS
    'Stalwart MTA hook ingest: resolves $username@herbmail.com recipients against profile.username and inserts one mail.messages row per accepted recipient. service_role only.';

ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) TO service_role;
COMMENT ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) IS
    'Stalwart MTA hook ingest. Caps how many mailboxes one call may write to at mail.ingest_recipient_cap(); addresses past the cap come back in rejected. A recipient already holding this Message-ID is accepted without a second row, so a redelivery lands once. service_role only.';

ALTER TABLE mail.messages DROP COLUMN from_verified;

-- Inbound ingest, MIME prologue, per-message caps and the stuck-outbound sweep.
-- Depends on mail_core.sql; mail_rpcs.sql calls these.

BEGIN;

-- mime_prologue and mail_rpcs.sql's header_value refer to each other.
SET LOCAL check_function_bodies = off;

CREATE OR REPLACE FUNCTION mail.ingest(p_from text, p_recipients text[], p_subject text DEFAULT NULL::text, p_body text DEFAULT NULL::text, p_headers jsonb DEFAULT '[]'::jsonb, p_sender_verified boolean DEFAULT false, p_header_from text DEFAULT NULL::text, p_dkim_aligned boolean DEFAULT false)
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
    v_header    text := lower(btrim(coalesce(p_header_from, '')));
    v_dkim      boolean := coalesce(p_dkim_aligned, false);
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
                                   from_verified, from_dkim_aligned, blocked)
        VALUES (v_user_id, 'smtp', 'in', v_from, NULL,
                v_subject, p_body, v_headers, v_msg_id, v_reply_to,
                coalesce(p_sender_verified, false), v_dkim,
                mail.receive_blocked(v_user_id, v_from, v_header, v_dkim));
        v_accepted := array_append(v_accepted, v_rcpt);
    END LOOP;

    RETURN jsonb_build_object(
        'accepted', to_jsonb(v_accepted),
        'rejected', to_jsonb(v_rejected)
    );
END;
$function$;

ALTER FUNCTION mail.ingest(p_from text, p_recipients text[], p_subject text, p_body text, p_headers jsonb, p_sender_verified boolean, p_header_from text, p_dkim_aligned boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.ingest(p_from text, p_recipients text[], p_subject text, p_body text, p_headers jsonb, p_sender_verified boolean, p_header_from text, p_dkim_aligned boolean) FROM PUBLIC;
COMMENT ON FUNCTION mail.ingest(p_from text, p_recipients text[], p_subject text, p_body text, p_headers jsonb, p_sender_verified boolean, p_header_from text, p_dkim_aligned boolean) IS
    'Stalwart MTA hook ingest: resolves $username@herbmail.com recipients against profile.username and inserts one mail.messages row per accepted recipient. service_role only. p_sender_verified is the hook''s own SPF result for the envelope sender; the reply-only rule trusts only verified senders. p_header_from and p_dkim_aligned feed the receive rules: an allow rule trusts the From: header only when DKIM aligns with it.';

CREATE OR REPLACE FUNCTION mail.mime_prologue(p_headers jsonb)
 RETURNS text
 LANGUAGE sql
 IMMUTABLE
 SET search_path TO ''
AS $function$
    SELECT nullif(concat_ws(E'\r\n',
        'Content-Type: ' || nullif(btrim(coalesce(
            mail.header_value(p_headers, 'content-type'), '')), ''),
        'Content-Transfer-Encoding: ' || nullif(btrim(coalesce(
            mail.header_value(p_headers, 'content-transfer-encoding'), '')), '')
    ), '');
$function$;

ALTER FUNCTION mail.mime_prologue(p_headers jsonb) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.mime_prologue(p_headers jsonb) FROM PUBLIC;

CREATE OR REPLACE FUNCTION mail.sweep_stuck_outbound(p_older_than interval DEFAULT '00:15:00'::interval)
 RETURNS bigint
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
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
$function$;

ALTER FUNCTION mail.sweep_stuck_outbound(p_older_than interval) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.sweep_stuck_outbound(p_older_than interval) FROM PUBLIC;
COMMENT ON FUNCTION mail.sweep_stuck_outbound(p_older_than interval) IS
    'Fails outbound rows left queued past the cutoff because the sender died between relaying and recording the result. Returns the row count. Idempotent; safe to call from a cron loop. Floors the interval at 1 minute so a mistaken call cannot fail in-flight sends.';

CREATE OR REPLACE FUNCTION mail.ingest_recipient_cap()
 RETURNS integer
 LANGUAGE sql
 IMMUTABLE
 SET search_path TO ''
AS $function$ SELECT 25 $function$;

ALTER FUNCTION mail.ingest_recipient_cap() OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.ingest_recipient_cap() FROM PUBLIC;

COMMIT;

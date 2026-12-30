-- migrate:up

-- An SMTP sender is never a member (#136 item 2). The Authentication-Results
-- header this trusted reaches the MTA hook as the client sent it; Stalwart's
-- own results are not in the hook request.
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

-- migrate:down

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
    v_from_user uuid;
    v_subject   text;
    v_headers   jsonb;
    v_spf_pass  boolean := false;
    v_msg_id    text;
    v_reply_to  text;
    v_accepted  text[] := '{}';
    v_rejected  text[] := '{}';
BEGIN
    v_headers := CASE WHEN jsonb_typeof(p_headers) = 'array' THEN p_headers ELSE '[]'::jsonb END;
    v_subject := left(regexp_replace(coalesce(p_subject, ''), '[\x01-\x1F\x7F]+', ' ', 'g'), 998);
    v_msg_id   := mail.clean_message_id(mail.header_value(v_headers, 'message-id'));
    v_reply_to := mail.parent_message_id(v_headers);

    SELECT bool_or(h ->> 1 ~* '(^|[[:space:];])spf=pass') INTO v_spf_pass
      FROM jsonb_array_elements(v_headers) AS h
     WHERE jsonb_typeof(h) = 'array'
       AND lower(h ->> 0) = 'authentication-results';
    IF coalesce(v_spf_pass, false) AND v_from ~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
        SELECT u.user_id INTO v_from_user
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_from;
    END IF;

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
        VALUES (v_user_id, 'smtp', 'in', v_from, v_from_user,
                v_subject, p_body, v_headers, v_msg_id, v_reply_to);
        v_accepted := array_append(v_accepted, v_rcpt);
    END LOOP;

    RETURN jsonb_build_object(
        'accepted', to_jsonb(v_accepted),
        'rejected', to_jsonb(v_rejected)
    );
END;
$function$;

-- migrate:up

CREATE OR REPLACE FUNCTION public.herbmail_outbound_prepare(
    p_user_id     uuid,
    p_to          text,
    p_subject     text,
    p_body        text,
    p_in_reply_to text DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '2s'
SET statement_timeout = '5s'
AS $$
DECLARE
    v_username text;
    v_to       text;
    v_from     text;
    v_subject  text;
    v_reply    text;
    v_sent_24h integer;
    v_peer     uuid;
    v_id       uuid;
BEGIN
    IF p_user_id IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_username');
    END IF;
    SELECT u.username INTO v_username
      FROM profile.username AS u
     WHERE u.user_id = p_user_id;
    IF v_username IS NULL OR v_username !~ '^[a-z0-9_-]{3,63}$' THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_username');
    END IF;
    v_from := v_username || '@herbmail.com';

    v_to := lower(btrim(coalesce(p_to, '')));
    IF octet_length(v_to) NOT BETWEEN 6 AND 254
       OR v_to !~ '^[a-z0-9._%+-]{1,64}@[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)+$'
    THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_recipient');
    END IF;
    IF v_to = v_from THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'self');
    END IF;
    IF p_body IS NULL OR btrim(p_body) = '' THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'empty_body');
    END IF;
    IF octet_length(p_body) > 65536 THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'too_large');
    END IF;

    v_subject := left(regexp_replace(coalesce(p_subject, ''), '[\x01-\x1F\x7F]+', ' ', 'g'), 998);
    v_reply   := nullif(btrim(coalesce(p_in_reply_to, '')), '');
    IF v_reply IS NOT NULL AND v_reply !~ '^<[^<>[:space:]]{1,250}>$' THEN
        v_reply := NULL;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended('mail.outbound:' || p_user_id::text, 0));

    -- Compared whole, never split on '@': 'x@herbmail.com@evil.example'
    -- splits to a local-looking domain.
    IF v_to ~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
        SELECT u.user_id INTO v_peer
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_to;
    END IF;

    -- Someone who wrote first consented by writing: an outside sender only
    -- when the hook's SPF check passed, a member only when their own sent
    -- row backs the mail this user received. Otherwise only a friendship the
    -- recipient accepted opens a conversation, and no consent held here
    -- covers a stranger's mailbox.
    IF v_peer IS NULL THEN
        IF NOT EXISTS (
            SELECT 1
              FROM mail.messages AS m
             WHERE m.user_id = p_user_id
               AND m.direction = 'in'
               AND m.from_verified
               AND lower(m.from_addr) = v_to
        ) THEN
            RETURN jsonb_build_object('ok', false, 'reason', 'not_a_reply');
        END IF;
    ELSIF NOT (
        EXISTS (
            SELECT 1
              FROM mail.messages AS m
             WHERE m.user_id = p_user_id
               AND m.direction = 'in'
               AND lower(m.from_addr) = v_to
        ) AND EXISTS (
            SELECT 1
              FROM mail.messages AS m
             WHERE m.user_id = v_peer
               AND m.direction = 'out'
               AND m.to_addr = v_from
        )
    ) AND NOT profile.may_contact(p_user_id, v_peer) THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'not_a_reply');
    END IF;

    SELECT count(*) INTO v_sent_24h
      FROM mail.messages AS m
     WHERE m.user_id = p_user_id
       AND m.direction = 'out'
       AND m.status IN ('queued', 'sent')
       AND m.received_at > now() - interval '24 hours';
    IF v_sent_24h >= mail.outbound_daily_cap() THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'daily_cap',
                                  'cap', mail.outbound_daily_cap());
    END IF;

    INSERT INTO mail.messages
        (user_id, via, direction, from_addr, from_user_id, to_addr,
         subject, body, in_reply_to, status)
    VALUES
        (p_user_id, 'smtp', 'out', v_from, p_user_id, v_to,
         v_subject, p_body, v_reply, 'queued')
    RETURNING id INTO v_id;

    RETURN jsonb_build_object('ok', true, 'id', v_id, 'from', v_from, 'to', v_to);
END;
$$;

-- migrate:down

CREATE OR REPLACE FUNCTION public.herbmail_outbound_prepare(
    p_user_id     uuid,
    p_to          text,
    p_subject     text,
    p_body        text,
    p_in_reply_to text DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '2s'
SET statement_timeout = '5s'
AS $$
DECLARE
    v_username text;
    v_to       text;
    v_from     text;
    v_subject  text;
    v_reply    text;
    v_sent_24h integer;
    v_peer     uuid;
    v_id       uuid;
BEGIN
    IF p_user_id IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_username');
    END IF;
    SELECT u.username INTO v_username
      FROM profile.username AS u
     WHERE u.user_id = p_user_id;
    IF v_username IS NULL OR v_username !~ '^[a-z0-9_-]{3,63}$' THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_username');
    END IF;
    v_from := v_username || '@herbmail.com';

    v_to := lower(btrim(coalesce(p_to, '')));
    IF octet_length(v_to) NOT BETWEEN 6 AND 254
       OR v_to !~ '^[a-z0-9._%+-]{1,64}@[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)+$'
    THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_recipient');
    END IF;
    IF v_to = v_from THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'self');
    END IF;
    IF p_body IS NULL OR btrim(p_body) = '' THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'empty_body');
    END IF;
    IF octet_length(p_body) > 65536 THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'too_large');
    END IF;

    v_subject := left(regexp_replace(coalesce(p_subject, ''), '[\x01-\x1F\x7F]+', ' ', 'g'), 998);
    v_reply   := nullif(btrim(coalesce(p_in_reply_to, '')), '');
    IF v_reply IS NOT NULL AND v_reply !~ '^<[^<>[:space:]]{1,250}>$' THEN
        v_reply := NULL;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended('mail.outbound:' || p_user_id::text, 0));

    -- Compared whole, never split on '@': 'x@herbmail.com@evil.example'
    -- splits to a local-looking domain.
    IF v_to ~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
        SELECT u.user_id INTO v_peer
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_to;
    END IF;

    -- Someone who wrote first consented by writing: an outside sender only
    -- when the hook's SPF check passed, a member by their own sent mail.
    -- Otherwise only a friendship the recipient accepted opens a
    -- conversation, and no consent held here covers a stranger's mailbox.
    IF NOT EXISTS (
        SELECT 1
          FROM mail.messages AS m
         WHERE m.user_id = p_user_id
           AND m.direction = 'in'
           AND m.from_verified
           AND lower(m.from_addr) = v_to
    ) AND NOT (v_peer IS NOT NULL AND EXISTS (
        SELECT 1
          FROM mail.messages AS m
         WHERE m.user_id = v_peer
           AND m.direction = 'out'
           AND m.status = 'sent'
           AND m.to_addr = v_from
    )) AND (v_peer IS NULL OR NOT profile.may_contact(p_user_id, v_peer)) THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'not_a_reply');
    END IF;

    SELECT count(*) INTO v_sent_24h
      FROM mail.messages AS m
     WHERE m.user_id = p_user_id
       AND m.direction = 'out'
       AND m.status IN ('queued', 'sent')
       AND m.received_at > now() - interval '24 hours';
    IF v_sent_24h >= mail.outbound_daily_cap() THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'daily_cap',
                                  'cap', mail.outbound_daily_cap());
    END IF;

    INSERT INTO mail.messages
        (user_id, via, direction, from_addr, from_user_id, to_addr,
         subject, body, in_reply_to, status)
    VALUES
        (p_user_id, 'smtp', 'out', v_from, p_user_id, v_to,
         v_subject, p_body, v_reply, 'queued')
    RETURNING id INTO v_id;

    RETURN jsonb_build_object('ok', true, 'id', v_id, 'from', v_from, 'to', v_to);
END;
$$;

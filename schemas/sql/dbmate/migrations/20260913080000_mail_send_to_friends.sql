-- migrate:up

-- herbmail could only ever reply. The gate exists because a fresh mailbox on
-- a new domain that can cold-mail anyone is a spam cannon and the domain's
-- reputation is what gets lost -- but it was broader than that risk. A
-- herbmail member writing to another herbmail member never leaves the system:
-- no external SMTP, no deliverability, no reputation at stake. That case was
-- blocked while being the only one carrying none of the risk.
--
-- profile.may_contact is now the second way through. It answers only for an
-- accepted friendship with no block in either direction, so opening a
-- conversation still requires the recipient to have agreed. External
-- addresses are unchanged and stay reply-only.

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

    -- Someone who wrote to you first consented by writing.
    IF NOT EXISTS (
        SELECT 1
          FROM mail.messages AS m
         WHERE m.user_id = p_user_id
           AND m.direction = 'in'
           AND lower(m.from_addr) = v_to
    ) THEN
        -- Otherwise the only way to open a conversation is a friendship the
        -- recipient accepted. Local addresses only: a cold mail to an
        -- external address is the deliverability risk this gate exists for,
        -- and no consent held here covers a stranger's mailbox. Compared
        -- whole, never split on '@' -- 'x@herbmail.com@evil.example' splits
        -- to a local-looking domain.
        IF v_to ~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
            SELECT u.user_id INTO v_peer
              FROM profile.username AS u
             WHERE u.username || '@herbmail.com' = v_to;
        END IF;

        IF v_peer IS NULL OR NOT profile.may_contact(p_user_id, v_peer) THEN
            RETURN jsonb_build_object('ok', false, 'reason', 'not_a_reply');
        END IF;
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

-- profile.get_id_by_username exists in the schema mirror but was never in a
-- migration, so it is absent from the database -- as is normalize_username,
-- which it calls. 20260913070000's proxy_ functions referenced it and would
-- have thrown on first call: plpgsql resolves a function body at execution,
-- so nothing caught it until one was actually invoked. Resolution is done
-- here instead, against the table's own guarantees (the username CHECKs make
-- it lowercase, trimmed and [a-z0-9_-]{3,63}), with no dependency on
-- functions that are not really there.
CREATE OR REPLACE FUNCTION profile.user_id_for_username(p_username text)
RETURNS uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT u.user_id
      FROM profile.username AS u
     WHERE u.username = lower(btrim(coalesce(p_username, '')))
     LIMIT 1;
$$;

ALTER FUNCTION profile.user_id_for_username(text) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile.user_id_for_username(text) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile.user_id_for_username(text) TO authenticated, service_role;

CREATE OR REPLACE FUNCTION profile.proxy_friend_request(p_username text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me     uuid := auth.uid();
    v_target uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_target := profile.user_id_for_username(p_username);
    IF v_target IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_friend_request(v_me, v_target);
END;
$$;

ALTER FUNCTION profile.proxy_friend_request(text) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile.proxy_friend_request(text) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile.proxy_friend_request(text) TO authenticated, service_role;

CREATE OR REPLACE FUNCTION profile.proxy_friend_remove(p_username text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me     uuid := auth.uid();
    v_target uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_target := profile.user_id_for_username(p_username);
    IF v_target IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_friend_remove(v_me, v_target);
END;
$$;

ALTER FUNCTION profile.proxy_friend_remove(text) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile.proxy_friend_remove(text) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile.proxy_friend_remove(text) TO authenticated, service_role;

CREATE OR REPLACE FUNCTION profile.proxy_block(p_username text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me     uuid := auth.uid();
    v_target uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_target := profile.user_id_for_username(p_username);
    IF v_target IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_block(v_me, v_target);
END;
$$;

ALTER FUNCTION profile.proxy_block(text) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile.proxy_block(text) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile.proxy_block(text) TO authenticated, service_role;

CREATE OR REPLACE FUNCTION profile.proxy_unblock(p_username text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me     uuid := auth.uid();
    v_target uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_target := profile.user_id_for_username(p_username);
    IF v_target IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_unblock(v_me, v_target);
END;
$$;

ALTER FUNCTION profile.proxy_unblock(text) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile.proxy_unblock(text) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile.proxy_unblock(text) TO authenticated, service_role;

CREATE OR REPLACE FUNCTION profile.proxy_friend_respond(
    p_username text,
    p_accept   boolean
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_me   uuid := auth.uid();
    v_peer uuid;
BEGIN
    IF v_me IS NULL THEN
        RAISE EXCEPTION 'Not authenticated' USING ERRCODE = '28000';
    END IF;
    v_peer := profile.user_id_for_username(p_username);
    IF v_peer IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;
    RETURN profile.service_friend_respond(v_me, v_peer, p_accept);
END;
$$;

ALTER FUNCTION profile.proxy_friend_respond(text, boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION profile.proxy_friend_respond(text, boolean) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile.proxy_friend_respond(text, boolean) TO authenticated, service_role;

-- herbmail-api verifies the JWT itself and holds a trusted user id, so it
-- calls the service_ surface rather than proxy_, which resolves auth.uid()
-- and would be null under the service key. These wrappers exist so that is
-- one round trip instead of resolving the username separately, and so the
-- API's RPC surface stays uniformly public.herbmail_*.

CREATE OR REPLACE FUNCTION public.herbmail_friend_list(
    p_user_id   uuid,
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT profile.service_friend_list(p_user_id, p_limit, p_before, p_before_id);
$$;

CREATE OR REPLACE FUNCTION public.herbmail_friend_act(
    p_user_id  uuid,
    p_username text,
    p_action   text,
    p_accept   boolean DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_peer uuid;
BEGIN
    IF p_user_id IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_request');
    END IF;
    v_peer := profile.user_id_for_username(p_username);
    IF v_peer IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;

    RETURN CASE p_action
        WHEN 'request' THEN profile.service_friend_request(p_user_id, v_peer)
        WHEN 'respond' THEN profile.service_friend_respond(p_user_id, v_peer, p_accept)
        WHEN 'remove'  THEN profile.service_friend_remove(p_user_id, v_peer)
        WHEN 'block'   THEN profile.service_block(p_user_id, v_peer)
        WHEN 'unblock' THEN profile.service_unblock(p_user_id, v_peer)
        ELSE jsonb_build_object('ok', false, 'reason', 'bad_action')
    END;
END;
$$;

ALTER FUNCTION public.herbmail_friend_list(uuid, integer, timestamptz, uuid) OWNER TO postgres;
ALTER FUNCTION public.herbmail_friend_act(uuid, text, text, boolean)         OWNER TO postgres;

REVOKE ALL ON FUNCTION public.herbmail_friend_list(uuid, integer, timestamptz, uuid) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.herbmail_friend_act(uuid, text, text, boolean)         FROM PUBLIC, anon, authenticated;

GRANT EXECUTE ON FUNCTION public.herbmail_friend_list(uuid, integer, timestamptz, uuid) TO service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_friend_act(uuid, text, text, boolean)         TO service_role;

-- migrate:down

-- Rolling back leaves 20260913070000's proxy_ functions referring to a
-- resolver that is gone again -- which is the state that migration shipped
-- in. They are unreachable either way; nothing regresses.
DROP FUNCTION IF EXISTS profile.user_id_for_username(text);

DROP FUNCTION IF EXISTS public.herbmail_friend_act(uuid, text, text, boolean);
DROP FUNCTION IF EXISTS public.herbmail_friend_list(uuid, integer, timestamptz, uuid);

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

    IF NOT EXISTS (
        SELECT 1
          FROM mail.messages AS m
         WHERE m.user_id = p_user_id
           AND m.direction = 'in'
           AND lower(m.from_addr) = v_to
    ) THEN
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

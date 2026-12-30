-- migrate:up

-- Whether an outbound row was sent with an API key or a signed-in session, so
-- the inbox can mark mail an agent sent. Set by services/mail, never the client.
ALTER TABLE mail.messages
    ADD COLUMN IF NOT EXISTS sent_by text NOT NULL DEFAULT 'session'
        CHECK (sent_by IN ('session', 'key'));

DROP FUNCTION IF EXISTS public.herbmail_outbound_prepare(uuid, text, text, text, text);

CREATE OR REPLACE FUNCTION public.herbmail_outbound_prepare(
    p_user_id     uuid,
    p_to          text,
    p_subject     text,
    p_body        text,
    p_in_reply_to text DEFAULT NULL,
    p_sent_by     text DEFAULT 'session'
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
    IF p_sent_by IS NULL OR p_sent_by NOT IN ('session', 'key') THEN
        RAISE EXCEPTION 'herbmail_outbound_prepare: sent_by must be session or key'
            USING ERRCODE = 'invalid_parameter_value';
    END IF;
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
         subject, body, in_reply_to, status, sent_by)
    VALUES
        (p_user_id, 'smtp', 'out', v_from, p_user_id, v_to,
         v_subject, p_body, v_reply, 'queued', p_sent_by)
    RETURNING id INTO v_id;

    RETURN jsonb_build_object('ok', true, 'id', v_id, 'from', v_from, 'to', v_to);
END;
$$;

ALTER FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text, text) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text, text) FROM anon, authenticated;
GRANT EXECUTE ON FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text, text) TO service_role;
COMMENT ON FUNCTION public.herbmail_outbound_prepare(p_user_id uuid, p_to text, p_subject text, p_body text, p_in_reply_to text, p_sent_by text) IS
    'herbmail-api outbound: enforces reply-only + daily cap and inserts a queued mail.messages row. p_sent_by is ''key'' when an API key sent it, ''session'' otherwise. service_role only.';

CREATE OR REPLACE FUNCTION mail.inbox_list(
    p_user_id   uuid,
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT coalesce(jsonb_agg(jsonb_build_object(
               'id',           m.id,
               'direction',    m.direction,
               'status',       m.status,
               'from_addr',    m.from_addr,
               'to_addr',      m.to_addr,
               'subject',      m.subject,
               'message_id',   m.message_id,
               'in_reply_to',  m.in_reply_to,
               'received_at',  m.received_at,
               'sent_at',      m.sent_at,
               'from_username', m.from_username,
               'sent_by',      m.sent_by,
               'has_body',     (m.body IS NOT NULL AND m.body <> '')
           ) ORDER BY m.received_at DESC, m.id DESC), '[]'::jsonb)
      FROM (
          SELECT m.*, fu.username AS from_username
            FROM mail.messages AS m
            LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
           WHERE p_user_id IS NOT NULL
             AND m.user_id = p_user_id
             AND (p_direction IS NULL OR m.direction = p_direction)
             AND ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (m.received_at, m.id) < (p_before, p_before_id)))
           ORDER BY m.received_at DESC, m.id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS m;
$$;

CREATE OR REPLACE FUNCTION mail.message_get(
    p_user_id uuid,
    p_id      uuid
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT jsonb_build_object(
               'id',           m.id,
               'direction',    m.direction,
               'status',       m.status,
               'via',          m.via,
               'from_addr',    m.from_addr,
               'to_addr',      m.to_addr,
               'subject',      m.subject,
               'body',         left(m.body, 1048576),
               'body_truncated', (length(coalesce(m.body, '')) > 1048576),
               'mime_prologue', mail.mime_prologue(m.headers),
               'message_id',   m.message_id,
               'in_reply_to',  m.in_reply_to,
               'received_at',  m.received_at,
               'sent_at',      m.sent_at,
               'error',        m.error,
               'from_username', fu.username,
               'sent_by',      m.sent_by
           )
      FROM mail.messages AS m
      LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
     WHERE p_user_id IS NOT NULL
       AND p_id IS NOT NULL
       AND m.user_id = p_user_id
       AND m.id = p_id;
$$;

CREATE OR REPLACE FUNCTION mail.thread_get(
    p_user_id   uuid,
    p_thread_id uuid,
    p_limit     integer DEFAULT 100
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT CASE WHEN count(*) = 0 THEN NULL ELSE jsonb_build_object(
               'thread_id', p_thread_id,
               'subject',   max(t.subject) FILTER (WHERE t.rn = 1),
               'messages',  jsonb_agg(jsonb_build_object(
                   'id',             t.id,
                   'direction',      t.direction,
                   'status',         t.status,
                   'via',            t.via,
                   'from_addr',      t.from_addr,
                   'to_addr',        t.to_addr,
                   'subject',        t.subject,
                   'body',           left(t.body, 1048576),
                   'body_truncated', (length(coalesce(t.body, '')) > 1048576),
                   'mime_prologue',  mail.mime_prologue(t.headers),
                   'message_id',     t.message_id,
                   'in_reply_to',    t.in_reply_to,
                   'received_at',    t.received_at,
                   'sent_at',        t.sent_at,
                   'error',          t.error,
                   'from_username',  t.from_username,
                   'sent_by',        t.sent_by
               ) ORDER BY t.received_at ASC, t.id ASC)
           ) END
      FROM (
          SELECT m.*,
                 fu.username AS from_username,
                 row_number() OVER (ORDER BY m.received_at ASC, m.id ASC) AS rn
            FROM mail.messages AS m
            LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
           WHERE p_user_id IS NOT NULL
             AND p_thread_id IS NOT NULL
             AND m.user_id = p_user_id
             AND m.thread_id = p_thread_id
           ORDER BY m.received_at ASC, m.id ASC
           LIMIT least(greatest(coalesce(p_limit, 100), 1), 500)
      ) AS t;
$$;

-- migrate:down

CREATE OR REPLACE FUNCTION mail.inbox_list(
    p_user_id   uuid,
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT coalesce(jsonb_agg(jsonb_build_object(
               'id',           m.id,
               'direction',    m.direction,
               'status',       m.status,
               'from_addr',    m.from_addr,
               'to_addr',      m.to_addr,
               'subject',      m.subject,
               'message_id',   m.message_id,
               'in_reply_to',  m.in_reply_to,
               'received_at',  m.received_at,
               'sent_at',      m.sent_at,
               'from_username', m.from_username,
               'has_body',     (m.body IS NOT NULL AND m.body <> '')
           ) ORDER BY m.received_at DESC, m.id DESC), '[]'::jsonb)
      FROM (
          SELECT m.*, fu.username AS from_username
            FROM mail.messages AS m
            LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
           WHERE p_user_id IS NOT NULL
             AND m.user_id = p_user_id
             AND (p_direction IS NULL OR m.direction = p_direction)
             AND ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (m.received_at, m.id) < (p_before, p_before_id)))
           ORDER BY m.received_at DESC, m.id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS m;
$$;

CREATE OR REPLACE FUNCTION mail.message_get(
    p_user_id uuid,
    p_id      uuid
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT jsonb_build_object(
               'id',           m.id,
               'direction',    m.direction,
               'status',       m.status,
               'via',          m.via,
               'from_addr',    m.from_addr,
               'to_addr',      m.to_addr,
               'subject',      m.subject,
               'body',         left(m.body, 1048576),
               'body_truncated', (length(coalesce(m.body, '')) > 1048576),
               'mime_prologue', mail.mime_prologue(m.headers),
               'message_id',   m.message_id,
               'in_reply_to',  m.in_reply_to,
               'received_at',  m.received_at,
               'sent_at',      m.sent_at,
               'error',        m.error,
               'from_username', fu.username
           )
      FROM mail.messages AS m
      LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
     WHERE p_user_id IS NOT NULL
       AND p_id IS NOT NULL
       AND m.user_id = p_user_id
       AND m.id = p_id;
$$;

CREATE OR REPLACE FUNCTION mail.thread_get(
    p_user_id   uuid,
    p_thread_id uuid,
    p_limit     integer DEFAULT 100
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT CASE WHEN count(*) = 0 THEN NULL ELSE jsonb_build_object(
               'thread_id', p_thread_id,
               'subject',   max(t.subject) FILTER (WHERE t.rn = 1),
               'messages',  jsonb_agg(jsonb_build_object(
                   'id',             t.id,
                   'direction',      t.direction,
                   'status',         t.status,
                   'via',            t.via,
                   'from_addr',      t.from_addr,
                   'to_addr',        t.to_addr,
                   'subject',        t.subject,
                   'body',           left(t.body, 1048576),
                   'body_truncated', (length(coalesce(t.body, '')) > 1048576),
                   'mime_prologue',  mail.mime_prologue(t.headers),
                   'message_id',     t.message_id,
                   'in_reply_to',    t.in_reply_to,
                   'received_at',    t.received_at,
                   'sent_at',        t.sent_at,
                   'error',          t.error,
                   'from_username',  t.from_username
               ) ORDER BY t.received_at ASC, t.id ASC)
           ) END
      FROM (
          SELECT m.*,
                 fu.username AS from_username,
                 row_number() OVER (ORDER BY m.received_at ASC, m.id ASC) AS rn
            FROM mail.messages AS m
            LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
           WHERE p_user_id IS NOT NULL
             AND p_thread_id IS NOT NULL
             AND m.user_id = p_user_id
             AND m.thread_id = p_thread_id
           ORDER BY m.received_at ASC, m.id ASC
           LIMIT least(greatest(coalesce(p_limit, 100), 1), 500)
      ) AS t;
$$;

DROP FUNCTION IF EXISTS public.herbmail_outbound_prepare(uuid, text, text, text, text, text);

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

ALTER FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text) FROM anon, authenticated;
GRANT EXECUTE ON FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text) TO service_role;
COMMENT ON FUNCTION public.herbmail_outbound_prepare(p_user_id uuid, p_to text, p_subject text, p_body text, p_in_reply_to text) IS
    'herbmail-api outbound: enforces reply-only + daily cap and inserts a queued mail.messages row. service_role only.';

ALTER TABLE mail.messages DROP COLUMN IF EXISTS sent_by;

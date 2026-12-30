-- migrate:up

-- Receive rules (#44): per-user allow/block by address or domain. Blocked mail
-- is stored and readable under Blocked but fans out to nothing.

ALTER TABLE mail.messages
    ADD COLUMN blocked boolean NOT NULL DEFAULT false,
    ADD COLUMN from_dkim_aligned boolean NOT NULL DEFAULT false;

COMMENT ON COLUMN mail.messages.blocked IS
    'A receive rule held this inbound row back: listed only under Blocked, never emitted as an event.';
COMMENT ON COLUMN mail.messages.from_dkim_aligned IS
    'The MTA hook found a passing DKIM signature whose d= aligns with the From: header domain.';

CREATE INDEX messages_blocked_idx
    ON mail.messages (user_id, received_at DESC, id DESC)
    WHERE blocked;

CREATE TABLE mail.receive_rules (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    action     text        NOT NULL CHECK (action IN ('allow', 'block')),
    pattern    text        NOT NULL CHECK (pattern ~ '^([a-z0-9._+-]{1,64}@)?([a-z0-9-]{1,63}\.)+[a-z0-9-]{2,63}$'),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, pattern)
);

ALTER TABLE mail.receive_rules ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON mail.receive_rules FROM PUBLIC, anon, authenticated, service_role;

COMMENT ON TABLE mail.receive_rules IS
    'Per-user receive rules. pattern is an address or a domain (which also covers its subdomains). Block beats allow; once a user has any allow rule, mail is delivered only when an allow rule matches a DKIM-aligned From:.';

CREATE FUNCTION mail.rule_matches(p_pattern text, p_addr text)
RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT coalesce(p_addr, '') LIKE '%_@_%'
       AND CASE WHEN strpos(p_pattern, '@') > 0
                THEN p_addr = p_pattern
                ELSE split_part(p_addr, '@', 2) = p_pattern
                  OR right(split_part(p_addr, '@', 2), length(p_pattern) + 1) = '.' || p_pattern
           END;
$$;

CREATE FUNCTION mail.receive_blocked(
    p_user_id      uuid,
    p_envelope     text,
    p_header_from  text,
    p_dkim_aligned boolean
)
RETURNS boolean
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT EXISTS (
               SELECT 1 FROM mail.receive_rules AS r
                WHERE r.user_id = p_user_id AND r.action = 'block'
                  AND (mail.rule_matches(r.pattern, p_envelope)
                       OR EXISTS (SELECT 1 FROM unnest(string_to_array(p_header_from, ',')) AS a(addr)
                                  WHERE mail.rule_matches(r.pattern, btrim(a.addr)))))
        OR (EXISTS (SELECT 1 FROM mail.receive_rules AS r
                     WHERE r.user_id = p_user_id AND r.action = 'allow')
            AND NOT (coalesce(p_dkim_aligned, false) AND EXISTS (
                SELECT 1 FROM mail.receive_rules AS r
                 WHERE r.user_id = p_user_id AND r.action = 'allow'
                   AND mail.rule_matches(r.pattern, p_header_from))));
$$;

ALTER FUNCTION mail.rule_matches(text, text) OWNER TO postgres;
ALTER FUNCTION mail.receive_blocked(uuid, text, text, boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.rule_matches(text, text) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.receive_blocked(uuid, text, text, boolean) FROM PUBLIC, anon, authenticated, service_role;

DROP FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean);
DROP FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean);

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

CREATE OR REPLACE FUNCTION public.stalwart_ingest(p_from text, p_recipients text[], p_subject text DEFAULT NULL::text, p_body text DEFAULT NULL::text, p_headers jsonb DEFAULT '[]'::jsonb, p_sender_verified boolean DEFAULT false, p_header_from text DEFAULT NULL::text, p_dkim_aligned boolean DEFAULT false)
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

    v_result := mail.ingest(p_from, v_fresh, p_subject, p_body, p_headers, p_sender_verified,
                            p_header_from, p_dkim_aligned);

    RETURN jsonb_build_object(
        'accepted', coalesce(v_result -> 'accepted', '[]'::jsonb) || to_jsonb(v_stored),
        'rejected', coalesce(v_result -> 'rejected', '[]'::jsonb) || to_jsonb(v_overflow)
    );
END;
$function$;

ALTER FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean, text, boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean, text, boolean) FROM PUBLIC, anon, authenticated, service_role;
ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean, text, boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean, text, boolean) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean, text, boolean) TO service_role;
COMMENT ON FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean, text, boolean) IS
    'Stalwart MTA hook ingest: resolves $username@herbmail.com recipients against profile.username and inserts one mail.messages row per accepted recipient. service_role only. p_sender_verified is the hook''s own SPF result for the envelope sender; the reply-only rule trusts only verified senders. p_header_from and p_dkim_aligned feed the receive rules: an allow rule trusts the From: header only when DKIM aligns with it.';
COMMENT ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean, text, boolean) IS
    'Stalwart MTA hook ingest. Caps how many mailboxes one call may write to at mail.ingest_recipient_cap(); addresses past the cap come back in rejected. A recipient already holding this Message-ID is accepted without a second row, so a redelivery lands once. service_role only. p_sender_verified is the hook''s own SPF result for the envelope sender; the reply-only rule trusts only verified senders. p_header_from and p_dkim_aligned feed the receive rules: an allow rule trusts the From: header only when DKIM aligns with it.';

-- Blocked rows stay readable by id and under Blocked, and nowhere else.

CREATE OR REPLACE FUNCTION mail.inbox_list(p_user_id uuid, p_limit integer DEFAULT 50, p_before timestamp with time zone DEFAULT NULL::timestamp with time zone, p_before_id uuid DEFAULT NULL::uuid, p_direction text DEFAULT NULL::text)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '5s'
AS $function$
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
             AND NOT m.blocked
             AND (p_direction IS NULL OR m.direction = p_direction)
             AND ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (m.received_at, m.id) < (p_before, p_before_id)))
           ORDER BY m.received_at DESC, m.id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS m;
$function$;

CREATE OR REPLACE FUNCTION mail.thread_list(p_user_id uuid, p_limit integer DEFAULT 50, p_before timestamp with time zone DEFAULT NULL::timestamp with time zone, p_before_id uuid DEFAULT NULL::uuid, p_direction text DEFAULT NULL::text)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '5s'
AS $function$
    SELECT coalesce(jsonb_agg(jsonb_build_object(
               'thread_id',      t.thread_id,
               'subject',        t.subject,
               'participants',   t.participants,
               'message_count',  t.message_count,
               'last_activity',  t.last_activity,
               'last_direction', t.last_direction,
               'last_status',    t.last_status,
               'last_body',      left(t.last_body, 8192),
               'last_mime_prologue', mail.mime_prologue(t.last_headers),
               'has_failure',    t.has_failure
           ) ORDER BY t.last_activity DESC, t.thread_id DESC), '[]'::jsonb)
      FROM (
          SELECT g.thread_id,
                 g.last_activity,
                 g.message_count,
                 g.has_failure,
                 last_msg.subject,
                 last_msg.direction AS last_direction,
                 last_msg.status    AS last_status,
                 last_msg.body      AS last_body,
                 last_msg.last_headers,
                 g.participants
            FROM (
                SELECT m.thread_id,
                       m.user_id,
                       max(m.received_at) AS last_activity,
                       count(*)           AS message_count,
                       bool_or(m.status = 'failed') AS has_failure,
                       (SELECT coalesce(jsonb_agg(DISTINCT addr), '[]'::jsonb)
                          FROM (
                              SELECT m2.from_addr AS addr
                                FROM mail.messages AS m2
                               WHERE m2.user_id = m.user_id
                                 AND m2.thread_id = m.thread_id
                                 AND m2.from_addr IS NOT NULL
                                 AND NOT m2.blocked
                               UNION
                              SELECT m3.to_addr
                                FROM mail.messages AS m3
                               WHERE m3.user_id = m.user_id
                                 AND m3.thread_id = m.thread_id
                                 AND m3.to_addr IS NOT NULL
                                 AND NOT m3.blocked
                          ) AS addrs) AS participants
                  FROM mail.messages AS m
                 WHERE p_user_id IS NOT NULL
                   AND m.user_id = p_user_id
                   AND m.thread_id IS NOT NULL
                   AND NOT m.blocked
                   AND (p_direction IS NULL OR EXISTS (
                           SELECT 1 FROM mail.messages AS d
                            WHERE d.user_id = m.user_id
                              AND d.thread_id = m.thread_id
                              AND d.direction = p_direction
                              AND NOT d.blocked))
                 GROUP BY m.user_id, m.thread_id
            ) AS g
            JOIN LATERAL (
                SELECT lm.subject, lm.direction, lm.status, lm.body,
                       lm.headers AS last_headers
                  FROM mail.messages AS lm
                 WHERE lm.user_id = g.user_id
                   AND lm.thread_id = g.thread_id
                   AND NOT lm.blocked
                 ORDER BY lm.received_at DESC, lm.id DESC
                 LIMIT 1
            ) AS last_msg ON TRUE
           WHERE ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (g.last_activity, g.thread_id) < (p_before, p_before_id)))
           ORDER BY g.last_activity DESC, g.thread_id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS t;
$function$;

CREATE OR REPLACE FUNCTION mail.thread_get(p_user_id uuid, p_thread_id uuid, p_limit integer DEFAULT 100)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '5s'
AS $function$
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
             AND NOT m.blocked
           ORDER BY m.received_at ASC, m.id ASC
           LIMIT least(greatest(coalesce(p_limit, 100), 1), 500)
      ) AS t;
$function$;

CREATE OR REPLACE FUNCTION mail.mailbox_stats(p_user_id uuid)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '5s'
AS $function$
    SELECT jsonb_build_object(
               'username', u.username,
               'address',  CASE WHEN u.username ~ '^[a-z0-9_-]{3,63}$'
                                THEN u.username || '@herbmail.com' END,
               'inbound',  (SELECT count(*) FROM mail.messages AS m
                             WHERE m.user_id = p_user_id AND m.direction = 'in'
                               AND NOT m.blocked),
               'outbound', (SELECT count(*) FROM mail.messages AS m
                             WHERE m.user_id = p_user_id AND m.direction = 'out'),
               'sent_24h', (SELECT count(*) FROM mail.messages AS m
                             WHERE m.user_id = p_user_id
                               AND m.direction = 'out'
                               AND m.status IN ('queued', 'sent')
                               AND m.received_at > now() - interval '24 hours'),
               'daily_cap', mail.outbound_daily_cap(),
               'retention_days', 90
           )
      FROM (SELECT p_user_id AS user_id) AS me
      LEFT JOIN profile.username AS u ON u.user_id = me.user_id
     WHERE p_user_id IS NOT NULL;
$function$;

CREATE OR REPLACE FUNCTION events.mail_message_event()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_type    text;
    v_payload jsonb := jsonb_build_object(
        'message_id',  NEW.id,
        'thread_id',   NEW.thread_id,
        'from',        NEW.from_addr,
        'to',          NEW.to_addr,
        'subject',     NEW.subject,
        'received_at', NEW.received_at,
        'sent_at',     NEW.sent_at
    );
BEGIN
    IF NEW.blocked THEN
        RETURN NULL;
    END IF;

    IF TG_OP = 'INSERT' AND NEW.thread_id = NEW.id THEN
        PERFORM events.emit(NEW.user_id, 'mail.thread.created',
                            v_payload || jsonb_build_object('direction', NEW.direction));
    END IF;

    IF TG_OP = 'INSERT' AND NEW.direction = 'in' THEN
        v_type := 'mail.message.received';
    ELSIF TG_OP = 'UPDATE' AND NEW.direction = 'out'
          AND OLD.status IS DISTINCT FROM NEW.status
          AND NEW.status IN ('sent', 'failed') THEN
        v_type := 'mail.message.' || NEW.status;
    ELSE
        RETURN NULL;
    END IF;

    PERFORM events.emit(NEW.user_id, v_type, v_payload);
    RETURN NULL;
END;
$$;

-- A visible message never joins a thread rooted in blocked mail, so its
-- thread is created visibly and emits mail.thread.created.
CREATE OR REPLACE FUNCTION mail.assign_thread()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    known boolean;
    v_subj text;
    v_peer text;
BEGIN
    IF NEW.thread_id IS NOT NULL THEN
        SELECT EXISTS (
            SELECT 1
              FROM mail.messages AS own
             WHERE own.user_id = NEW.user_id
               AND own.thread_id = NEW.thread_id
               AND (NEW.blocked OR NOT own.blocked)
        ) INTO known;

        IF known THEN
            RETURN NEW;
        END IF;

        NEW.thread_id := NULL;
    END IF;

    IF NEW.in_reply_to IS NOT NULL THEN
        SELECT parent.thread_id
          INTO NEW.thread_id
          FROM mail.messages AS parent
         WHERE parent.user_id = NEW.user_id
           AND parent.message_id = NEW.in_reply_to
           AND parent.thread_id IS NOT NULL
           AND (NEW.blocked OR NOT parent.blocked)
         ORDER BY parent.received_at ASC
         LIMIT 1;
    END IF;

    IF NEW.thread_id IS NULL THEN
        v_subj := mail.normalized_subject(NEW.subject);
        v_peer := mail.peer_addr(NEW.direction, NEW.from_addr, NEW.to_addr);
        IF v_subj <> '' AND v_peer <> '' THEN
            SELECT prior.thread_id
              INTO NEW.thread_id
              FROM mail.messages AS prior
             WHERE prior.user_id = NEW.user_id
               AND prior.thread_id IS NOT NULL
               AND (NEW.blocked OR NOT prior.blocked)
               AND prior.subject IS NOT NULL
               AND btrim(prior.subject) <> ''
               AND mail.peer_addr(prior.direction, prior.from_addr, prior.to_addr) = v_peer
               AND mail.normalized_subject(prior.subject) = v_subj
               AND prior.received_at >= coalesce(NEW.received_at, now()) - interval '30 days'
             ORDER BY prior.received_at DESC
             LIMIT 1;
        END IF;
    END IF;

    NEW.thread_id := coalesce(NEW.thread_id, NEW.id);
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION mail.assign_thread() FROM PUBLIC, anon, authenticated;

CREATE FUNCTION mail.blocked_list(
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
               'from_username', NULL,
               'has_body',     (m.body IS NOT NULL AND m.body <> '')
           ) ORDER BY m.received_at DESC, m.id DESC), '[]'::jsonb)
      FROM (
          SELECT m.*
            FROM mail.messages AS m
           WHERE p_user_id IS NOT NULL
             AND m.user_id = p_user_id
             AND m.blocked
             AND ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (m.received_at, m.id) < (p_before, p_before_id)))
           ORDER BY m.received_at DESC, m.id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS m;
$$;

CREATE FUNCTION public.herbmail_blocked_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.blocked_list(apikeys.caller('mail:read'), p_limit, p_before, p_before_id);
END;
$$;

-- Rules are managed by session only, as webhooks are: a key cannot widen what
-- reaches its own inbox.
CREATE FUNCTION mail.rule_json(r mail.receive_rules)
RETURNS jsonb
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT jsonb_build_object('id', r.id, 'action', r.action, 'pattern', r.pattern,
                              'created_at', r.created_at);
$$;

CREATE FUNCTION public.herbmail_receive_rule_list()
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
    RETURN coalesce((SELECT jsonb_agg(mail.rule_json(r) ORDER BY r.action, r.pattern)
                       FROM mail.receive_rules AS r WHERE r.user_id = v_uid), '[]'::jsonb);
END;
$$;

CREATE FUNCTION public.herbmail_receive_rule_set(p_action text, p_pattern text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid     uuid := (SELECT auth.uid());
    v_pattern text := ltrim(lower(btrim(coalesce(p_pattern, ''))), '@');
    v_row     mail.receive_rules;
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    IF p_action IS NULL OR p_action NOT IN ('allow', 'block') THEN
        RAISE EXCEPTION 'bad_rule_action' USING ERRCODE = '22023';
    END IF;
    IF v_pattern !~ '^([a-z0-9._+-]{1,64}@)?([a-z0-9-]{1,63}\.)+[a-z0-9-]{2,63}$' THEN
        RAISE EXCEPTION 'bad_rule_pattern' USING ERRCODE = '22023';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM mail.receive_rules WHERE user_id = v_uid AND pattern = v_pattern)
       AND (SELECT count(*) FROM mail.receive_rules WHERE user_id = v_uid) >= 500 THEN
        RAISE EXCEPTION 'too_many_rules' USING ERRCODE = '22023';
    END IF;
    INSERT INTO mail.receive_rules (user_id, action, pattern)
    VALUES (v_uid, p_action, v_pattern)
    ON CONFLICT (user_id, pattern) DO UPDATE SET action = EXCLUDED.action
    RETURNING * INTO v_row;
    RETURN mail.rule_json(v_row);
END;
$$;

CREATE FUNCTION public.herbmail_receive_rule_delete(p_id uuid)
RETURNS boolean
LANGUAGE plpgsql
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
    DELETE FROM mail.receive_rules WHERE id = p_id AND user_id = v_uid;
    RETURN FOUND;
END;
$$;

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
               AND NOT m.blocked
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
               AND NOT m.blocked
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

ALTER FUNCTION mail.blocked_list(uuid, integer, timestamptz, uuid) OWNER TO postgres;
ALTER FUNCTION public.herbmail_blocked_list(integer, timestamptz, uuid) OWNER TO postgres;
ALTER FUNCTION mail.rule_json(mail.receive_rules) OWNER TO postgres;
ALTER FUNCTION public.herbmail_receive_rule_list() OWNER TO postgres;
ALTER FUNCTION public.herbmail_receive_rule_set(text, text) OWNER TO postgres;
ALTER FUNCTION public.herbmail_receive_rule_delete(uuid) OWNER TO postgres;

REVOKE ALL ON FUNCTION mail.blocked_list(uuid, integer, timestamptz, uuid) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.rule_json(mail.receive_rules) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION public.herbmail_blocked_list(integer, timestamptz, uuid) FROM PUBLIC, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_blocked_list(integer, timestamptz, uuid) TO anon, authenticated;
REVOKE ALL ON FUNCTION public.herbmail_receive_rule_list() FROM PUBLIC, anon, service_role;
REVOKE ALL ON FUNCTION public.herbmail_receive_rule_set(text, text) FROM PUBLIC, anon, service_role;
REVOKE ALL ON FUNCTION public.herbmail_receive_rule_delete(uuid) FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_receive_rule_list() TO authenticated;
GRANT EXECUTE ON FUNCTION public.herbmail_receive_rule_set(text, text) TO authenticated;
GRANT EXECUTE ON FUNCTION public.herbmail_receive_rule_delete(uuid) TO authenticated;

-- migrate:down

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

DROP FUNCTION public.herbmail_receive_rule_delete(uuid);
DROP FUNCTION public.herbmail_receive_rule_set(text, text);
DROP FUNCTION public.herbmail_receive_rule_list();
DROP FUNCTION mail.rule_json(mail.receive_rules);
DROP FUNCTION public.herbmail_blocked_list(integer, timestamptz, uuid);
DROP FUNCTION mail.blocked_list(uuid, integer, timestamptz, uuid);

DROP FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean, text, boolean);
DROP FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean, text, boolean);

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
ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean) TO service_role;
COMMENT ON FUNCTION mail.ingest(text, text[], text, text, jsonb, boolean) IS
    'Stalwart MTA hook ingest: resolves $username@herbmail.com recipients against profile.username and inserts one mail.messages row per accepted recipient. service_role only. p_sender_verified is the hook''s own SPF result for the envelope sender; the reply-only rule trusts only verified senders.';
COMMENT ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean) IS
    'Stalwart MTA hook ingest. Caps how many mailboxes one call may write to at mail.ingest_recipient_cap(); addresses past the cap come back in rejected. A recipient already holding this Message-ID is accepted without a second row, so a redelivery lands once. service_role only. p_sender_verified is the hook''s own SPF result for the envelope sender; the reply-only rule trusts only verified senders.';

CREATE OR REPLACE FUNCTION mail.inbox_list(p_user_id uuid, p_limit integer DEFAULT 50, p_before timestamp with time zone DEFAULT NULL::timestamp with time zone, p_before_id uuid DEFAULT NULL::uuid, p_direction text DEFAULT NULL::text)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '5s'
AS $function$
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
$function$;

CREATE OR REPLACE FUNCTION mail.thread_list(p_user_id uuid, p_limit integer DEFAULT 50, p_before timestamp with time zone DEFAULT NULL::timestamp with time zone, p_before_id uuid DEFAULT NULL::uuid, p_direction text DEFAULT NULL::text)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '5s'
AS $function$
    SELECT coalesce(jsonb_agg(jsonb_build_object(
               'thread_id',      t.thread_id,
               'subject',        t.subject,
               'participants',   t.participants,
               'message_count',  t.message_count,
               'last_activity',  t.last_activity,
               'last_direction', t.last_direction,
               'last_status',    t.last_status,
               'last_body',      left(t.last_body, 8192),
               'last_mime_prologue', mail.mime_prologue(t.last_headers),
               'has_failure',    t.has_failure
           ) ORDER BY t.last_activity DESC, t.thread_id DESC), '[]'::jsonb)
      FROM (
          SELECT g.thread_id,
                 g.last_activity,
                 g.message_count,
                 g.has_failure,
                 last_msg.subject,
                 last_msg.direction AS last_direction,
                 last_msg.status    AS last_status,
                 last_msg.body      AS last_body,
                 last_msg.last_headers,
                 g.participants
            FROM (
                SELECT m.thread_id,
                       m.user_id,
                       max(m.received_at) AS last_activity,
                       count(*)           AS message_count,
                       bool_or(m.status = 'failed') AS has_failure,
                       (SELECT coalesce(jsonb_agg(DISTINCT addr), '[]'::jsonb)
                          FROM (
                              SELECT m2.from_addr AS addr
                                FROM mail.messages AS m2
                               WHERE m2.user_id = m.user_id
                                 AND m2.thread_id = m.thread_id
                                 AND m2.from_addr IS NOT NULL
                               UNION
                              SELECT m3.to_addr
                                FROM mail.messages AS m3
                               WHERE m3.user_id = m.user_id
                                 AND m3.thread_id = m.thread_id
                                 AND m3.to_addr IS NOT NULL
                          ) AS addrs) AS participants
                  FROM mail.messages AS m
                 WHERE p_user_id IS NOT NULL
                   AND m.user_id = p_user_id
                   AND m.thread_id IS NOT NULL
                   AND (p_direction IS NULL OR EXISTS (
                           SELECT 1 FROM mail.messages AS d
                            WHERE d.user_id = m.user_id
                              AND d.thread_id = m.thread_id
                              AND d.direction = p_direction))
                 GROUP BY m.user_id, m.thread_id
            ) AS g
            JOIN LATERAL (
                SELECT lm.subject, lm.direction, lm.status, lm.body,
                       lm.headers AS last_headers
                  FROM mail.messages AS lm
                 WHERE lm.user_id = g.user_id
                   AND lm.thread_id = g.thread_id
                 ORDER BY lm.received_at DESC, lm.id DESC
                 LIMIT 1
            ) AS last_msg ON TRUE
           WHERE ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (g.last_activity, g.thread_id) < (p_before, p_before_id)))
           ORDER BY g.last_activity DESC, g.thread_id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS t;
$function$;

CREATE OR REPLACE FUNCTION mail.thread_get(p_user_id uuid, p_thread_id uuid, p_limit integer DEFAULT 100)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '5s'
AS $function$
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
$function$;

CREATE OR REPLACE FUNCTION mail.mailbox_stats(p_user_id uuid)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '5s'
AS $function$
    SELECT jsonb_build_object(
               'username', u.username,
               'address',  CASE WHEN u.username ~ '^[a-z0-9_-]{3,63}$'
                                THEN u.username || '@herbmail.com' END,
               'inbound',  (SELECT count(*) FROM mail.messages AS m
                             WHERE m.user_id = p_user_id AND m.direction = 'in'),
               'outbound', (SELECT count(*) FROM mail.messages AS m
                             WHERE m.user_id = p_user_id AND m.direction = 'out'),
               'sent_24h', (SELECT count(*) FROM mail.messages AS m
                             WHERE m.user_id = p_user_id
                               AND m.direction = 'out'
                               AND m.status IN ('queued', 'sent')
                               AND m.received_at > now() - interval '24 hours'),
               'daily_cap', mail.outbound_daily_cap(),
               'retention_days', 90
           )
      FROM (SELECT p_user_id AS user_id) AS me
      LEFT JOIN profile.username AS u ON u.user_id = me.user_id
     WHERE p_user_id IS NOT NULL;
$function$;

CREATE OR REPLACE FUNCTION events.mail_message_event()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_type    text;
    v_payload jsonb := jsonb_build_object(
        'message_id',  NEW.id,
        'thread_id',   NEW.thread_id,
        'from',        NEW.from_addr,
        'to',          NEW.to_addr,
        'subject',     NEW.subject,
        'received_at', NEW.received_at,
        'sent_at',     NEW.sent_at
    );
BEGIN
    IF TG_OP = 'INSERT' AND NEW.thread_id = NEW.id THEN
        PERFORM events.emit(NEW.user_id, 'mail.thread.created',
                            v_payload || jsonb_build_object('direction', NEW.direction));
    END IF;

    IF TG_OP = 'INSERT' AND NEW.direction = 'in' THEN
        v_type := 'mail.message.received';
    ELSIF TG_OP = 'UPDATE' AND NEW.direction = 'out'
          AND OLD.status IS DISTINCT FROM NEW.status
          AND NEW.status IN ('sent', 'failed') THEN
        v_type := 'mail.message.' || NEW.status;
    ELSE
        RETURN NULL;
    END IF;

    PERFORM events.emit(NEW.user_id, v_type, v_payload);
    RETURN NULL;
END;
$$;

CREATE OR REPLACE FUNCTION mail.assign_thread()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    known boolean;
    v_subj text;
    v_peer text;
BEGIN
    IF NEW.thread_id IS NOT NULL THEN
        SELECT EXISTS (
            SELECT 1
              FROM mail.messages AS own
             WHERE own.user_id = NEW.user_id
               AND own.thread_id = NEW.thread_id
        ) INTO known;

        IF known THEN
            RETURN NEW;
        END IF;

        NEW.thread_id := NULL;
    END IF;

    IF NEW.in_reply_to IS NOT NULL THEN
        SELECT parent.thread_id
          INTO NEW.thread_id
          FROM mail.messages AS parent
         WHERE parent.user_id = NEW.user_id
           AND parent.message_id = NEW.in_reply_to
           AND parent.thread_id IS NOT NULL
         ORDER BY parent.received_at ASC
         LIMIT 1;
    END IF;

    IF NEW.thread_id IS NULL THEN
        v_subj := mail.normalized_subject(NEW.subject);
        v_peer := mail.peer_addr(NEW.direction, NEW.from_addr, NEW.to_addr);

        -- An empty subject is not an identity: every "(no subject)" from one
        -- correspondent would otherwise become a single endless thread.
        IF v_subj <> '' AND v_peer <> '' THEN
            SELECT prior.thread_id
              INTO NEW.thread_id
              FROM mail.messages AS prior
             WHERE prior.user_id = NEW.user_id
               AND prior.thread_id IS NOT NULL
               -- Restates the partial index's predicate. Without it the
               -- planner cannot prove the index applies and falls back to
               -- messages_user_received_id_idx, leaving the new index as pure
               -- write cost on every insert.
               AND prior.subject IS NOT NULL
               AND btrim(prior.subject) <> ''
               AND mail.peer_addr(prior.direction, prior.from_addr, prior.to_addr) = v_peer
               AND mail.normalized_subject(prior.subject) = v_subj
               AND prior.received_at >= coalesce(NEW.received_at, now()) - interval '30 days'
             ORDER BY prior.received_at DESC
             LIMIT 1;
        END IF;
    END IF;

    NEW.thread_id := coalesce(NEW.thread_id, NEW.id);
    RETURN NEW;
END;
$$;

DROP FUNCTION mail.receive_blocked(uuid, text, text, boolean);
DROP FUNCTION mail.rule_matches(text, text);
DROP TABLE mail.receive_rules;

DROP INDEX mail.messages_blocked_idx;
ALTER TABLE mail.messages
    DROP COLUMN from_dkim_aligned,
    DROP COLUMN blocked;

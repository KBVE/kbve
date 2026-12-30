-- mail schema: single store for herbmail.com mail (inbound via the Stalwart
-- MTA hook, outbound via herbmail-api). Mirror of migrations
-- 20260807121000, 20260912040000, 20260912120000, 20261215222615. Review surface only.

CREATE SCHEMA IF NOT EXISTS mail;

-- ===========================================
-- TABLE
-- ===========================================

CREATE TABLE IF NOT EXISTS mail.messages (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    via         text        NOT NULL DEFAULT 'smtp'
                            CHECK (via IN ('smtp', 'internal')),
    from_addr   text        NOT NULL,
    from_user_id uuid       REFERENCES auth.users (id) ON DELETE SET NULL,
    subject     text,
    body        text,
    headers     jsonb       NOT NULL DEFAULT '[]'::jsonb,
    status      text        NOT NULL DEFAULT 'pending'
                            CHECK (status IN ('pending', 'processed', 'failed')),
    received_at timestamptz NOT NULL DEFAULT now()
);

COMMENT ON TABLE mail.messages IS
    'Single store for herbmail.com mail. via=smtp rows arrive from the Stalwart MTA hook; via=internal rows are user-to-user messages that never touch SMTP. Purged after 90 days by pg_cron. Reachable only through SECURITY DEFINER functions owned by postgres, which is why postgres is granted directly here -- it is not a superuser on this cluster and must not depend on its service_role membership for access.';

CREATE INDEX IF NOT EXISTS messages_user_received_id_idx
    ON mail.messages (user_id, received_at DESC, id DESC);

CREATE INDEX IF NOT EXISTS messages_pending_idx
    ON mail.messages (received_at)
    WHERE status = 'pending';

CREATE INDEX IF NOT EXISTS messages_received_idx
    ON mail.messages (received_at);

-- ===========================================
-- RLS + GRANTS
-- ===========================================

ALTER TABLE mail.messages ENABLE ROW LEVEL SECURITY;

GRANT USAGE ON SCHEMA mail TO authenticated, service_role;
GRANT SELECT ON mail.messages TO authenticated;

DROP POLICY IF EXISTS "messages_select_own" ON mail.messages;
CREATE POLICY "messages_select_own"
    ON mail.messages
    FOR SELECT
    TO authenticated
    USING (user_id = (SELECT auth.uid()));

-- ===========================================

ALTER TABLE mail.messages
    ADD COLUMN IF NOT EXISTS direction   text NOT NULL DEFAULT 'in'
        CHECK (direction IN ('in', 'out')),
    ADD COLUMN IF NOT EXISTS to_addr     text,
    ADD COLUMN IF NOT EXISTS message_id  text,
    ADD COLUMN IF NOT EXISTS in_reply_to text,
    ADD COLUMN IF NOT EXISTS sent_at     timestamptz,
    ADD COLUMN IF NOT EXISTS error       text;

ALTER TABLE mail.messages DROP CONSTRAINT IF EXISTS messages_status_check;
ALTER TABLE mail.messages
    ADD CONSTRAINT messages_status_check
    CHECK (status IN ('pending', 'processed', 'failed', 'queued', 'sent'));

ALTER TABLE mail.messages DROP CONSTRAINT IF EXISTS messages_outbound_to_check;
ALTER TABLE mail.messages
    ADD CONSTRAINT messages_outbound_to_check
    CHECK (direction = 'in' OR to_addr IS NOT NULL);

CREATE INDEX IF NOT EXISTS messages_outbound_user_idx
    ON mail.messages (user_id, received_at DESC)
    WHERE direction = 'out';

CREATE INDEX IF NOT EXISTS messages_inbound_from_idx
    ON mail.messages (user_id, lower(from_addr))
    WHERE direction = 'in';
-- The stuck-outbound sweep's predicate; the queued set stays nearly empty.
CREATE INDEX IF NOT EXISTS messages_outbound_queued_received_idx
    ON mail.messages (received_at)
    WHERE direction = 'out' AND status = 'queued';
CREATE INDEX IF NOT EXISTS messages_from_user_id_fkey_idx
    ON mail.messages (from_user_id);

COMMENT ON COLUMN mail.messages.direction IS
    'in = received through Stalwart or internally; out = sent by the user through herbmail-api.';

-- RETENTION — purge messages older than 90 days
-- ===========================================

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
           FROM cron.job
          WHERE jobname = 'mail-messages-purge';

        PERFORM cron.schedule(
            'mail-messages-purge',
            '17 4 * * *',
            $job$DELETE FROM mail.messages WHERE received_at < now() - interval '90 days'$job$
        );
    ELSE
        RAISE NOTICE 'pg_cron not installed — skipping mail-messages-purge schedule (local/dev).';
    END IF;
END;
$$;

-- ===========================================

-- ===========================================
-- THREADING (mirror of 20260912210000_mail_threads)
-- ===========================================


-- Conversation grouping for the herbmail inbox. Every message carries the id of
-- the message that started its conversation, so a reply arriving months later
-- still lands on the original thread instead of appearing as a loose row.
--
-- The root is resolved by walking in_reply_to -> message_id within one mailbox.
-- Threading is per user_id: two mailboxes that happen to see the same RFC
-- message id keep separate threads, and the walk can never cross between them.
--
-- herbmail_inbox_list / herbmail_message_get are deliberately left alone. Two
-- services call them today (herbmail-api and services/mail), so the thread
-- surface is additive: new functions, existing signatures untouched.

ALTER TABLE mail.messages
    ADD COLUMN IF NOT EXISTS thread_id uuid;

-- The MTA hook's SPF result for the envelope sender; the reply-only rule trusts
-- only verified senders.
ALTER TABLE mail.messages
    ADD COLUMN IF NOT EXISTS from_verified boolean NOT NULL DEFAULT false;

-- Whether services/mail sent an outbound row with an API key or a session.
ALTER TABLE mail.messages
    ADD COLUMN IF NOT EXISTS sent_by text NOT NULL DEFAULT 'session'
        CHECK (sent_by IN ('session', 'key'));

-- Resolve each message to the root of its reply chain. Messages whose parent is
-- absent (the other side of the conversation was never delivered here) root on
-- themselves, which is also the single-message case.
WITH RECURSIVE walk AS (
    SELECT m.id, m.user_id, m.id AS root_id, m.in_reply_to, 0 AS depth
      FROM mail.messages AS m
     WHERE m.thread_id IS NULL

    UNION ALL

    SELECT w.id, w.user_id, parent.id AS root_id, parent.in_reply_to, w.depth + 1
      FROM walk AS w
      JOIN mail.messages AS parent
        ON parent.user_id = w.user_id
       AND parent.message_id IS NOT NULL
       AND parent.message_id = w.in_reply_to
       AND parent.id <> w.id
     WHERE w.in_reply_to IS NOT NULL
       AND w.depth < 100
),
roots AS (
    SELECT DISTINCT ON (id) id, root_id
      FROM walk
     ORDER BY id, depth DESC
)
UPDATE mail.messages AS m
   SET thread_id = roots.root_id
  FROM roots
 WHERE m.id = roots.id
   AND m.thread_id IS NULL;

-- New rows inherit their parent's thread, or start one of their own. Doing this
-- in the database rather than the API keeps both services consistent without
-- either having to know the rule.
CREATE OR REPLACE FUNCTION mail.normalized_subject(p_subject text)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT btrim(regexp_replace(
        regexp_replace(lower(coalesce(p_subject, '')), '^\s*((re|fwd|fw)\s*:\s*)+', '', 'i'),
        '\s+', ' ', 'g'));
$$;

-- The other party, whichever direction the message went.
CREATE OR REPLACE FUNCTION mail.peer_addr(
    p_direction text,
    p_from_addr text,
    p_to_addr   text
)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT lower(btrim(coalesce(
        CASE WHEN p_direction = 'out' THEN p_to_addr ELSE p_from_addr END, '')));
$$;

ALTER FUNCTION mail.normalized_subject(text)      OWNER TO postgres;
ALTER FUNCTION mail.peer_addr(text, text, text)   OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.normalized_subject(text)    FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION mail.peer_addr(text, text, text) FROM PUBLIC, anon, authenticated;

CREATE INDEX IF NOT EXISTS messages_subject_fallback_idx
    ON mail.messages (
        user_id,
        mail.peer_addr(direction, from_addr, to_addr),
        mail.normalized_subject(subject),
        received_at
    )
 WHERE subject IS NOT NULL AND btrim(subject) <> '';

-- Live inserts: try headers first, exactly as before, and only reach for the
-- subject when they resolve nothing.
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

REVOKE ALL ON FUNCTION mail.assign_thread() FROM PUBLIC, anon, authenticated;

-- Repair what is already split.
--
-- A thread can hold messages that fall into two different subject groups --
-- a header-linked conversation whose subject changed, or one involving two
-- correspondents. A single pass then produces two rows mapping that thread to
-- two different roots, and UPDATE ... FROM picks one arbitrarily: the same
-- plan-dependent grouping this line of work already fixed once. A single pass
-- is also not transitive, so A merging into B while B merges into C leaves
-- A's rows at B and B's at C, splitting what should be one thread.
--
-- So the merge is computed as connected components. Each session contributes
-- a star from its threads to the session's earliest thread; the recursion
-- closes those into components; every component keeps the thread whose first
-- message is oldest. One row per thread, so the mapping is total and
-- deterministic, and merging is transitive by construction.
CREATE OR REPLACE FUNCTION mail.repair_subject_threads()
RETURNS void
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '120s'
AS $repair$
WITH RECURSIVE base AS (
    SELECT m.id, m.user_id, m.thread_id, m.received_at,
           mail.peer_addr(m.direction, m.from_addr, m.to_addr) AS peer,
           mail.normalized_subject(m.subject) AS subj
      FROM mail.messages AS m
     WHERE m.thread_id IS NOT NULL
       AND mail.normalized_subject(m.subject) <> ''
       AND mail.peer_addr(m.direction, m.from_addr, m.to_addr) <> ''
),
gapped AS (
    SELECT b.*,
           CASE WHEN b.received_at - lag(b.received_at)
                     OVER (PARTITION BY b.user_id, b.peer, b.subj ORDER BY b.received_at)
                     > interval '30 days'
                THEN 1 ELSE 0 END AS boundary
      FROM base AS b
),
sess AS (
    SELECT g.*,
           sum(g.boundary) OVER (PARTITION BY g.user_id, g.peer, g.subj
                                 ORDER BY g.received_at
                                 ROWS UNBOUNDED PRECEDING) AS session_no
      FROM gapped AS g
),
starred AS (
    SELECT s.user_id, s.thread_id,
           first_value(s.thread_id) OVER (
               PARTITION BY s.user_id, s.peer, s.subj, s.session_no
               ORDER BY s.received_at, s.id) AS session_root
      FROM sess AS s
),
edges AS (
    SELECT DISTINCT user_id, thread_id AS a, session_root AS b
      FROM starred WHERE thread_id <> session_root
    UNION
    SELECT DISTINCT user_id, session_root AS a, thread_id AS b
      FROM starred WHERE thread_id <> session_root
),
walk AS (
    SELECT e.user_id, e.a AS node, e.a AS seen FROM edges AS e

    UNION

    SELECT w.user_id, e.b, w.seen
      FROM walk AS w
      JOIN edges AS e ON e.user_id = w.user_id AND e.a = w.node
),
component AS (
    -- uuid has comparison operators but no min aggregate.
    SELECT user_id, node, (array_agg(seen ORDER BY seen))[1] AS comp
      FROM walk GROUP BY user_id, node
),
thread_start AS (
    SELECT user_id, thread_id, min(received_at) AS started
      FROM mail.messages WHERE thread_id IS NOT NULL GROUP BY user_id, thread_id
),
keeper AS (
    SELECT c.user_id, c.comp,
           (array_agg(c.node ORDER BY t.started ASC, c.node ASC))[1] AS keep
      FROM component AS c
      JOIN thread_start AS t ON t.user_id = c.user_id AND t.thread_id = c.node
     GROUP BY c.user_id, c.comp
),
remap AS (
    SELECT c.user_id, c.node AS old_thread, k.keep
      FROM component AS c
      JOIN keeper AS k ON k.user_id = c.user_id AND k.comp = c.comp
     WHERE c.node <> k.keep
)
UPDATE mail.messages AS m
   SET thread_id = remap.keep
  FROM remap
 WHERE m.user_id = remap.user_id
   AND m.thread_id = remap.old_thread;
$repair$;

ALTER FUNCTION mail.repair_subject_threads() OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.repair_subject_threads() FROM PUBLIC, anon, authenticated;


REVOKE ALL ON FUNCTION mail.assign_thread() FROM PUBLIC, anon, authenticated;


DROP TRIGGER IF EXISTS messages_assign_thread ON mail.messages;
CREATE TRIGGER messages_assign_thread
    BEFORE INSERT ON mail.messages
    FOR EACH ROW
    EXECUTE FUNCTION mail.assign_thread();

CREATE INDEX IF NOT EXISTS messages_user_message_id_idx
    ON mail.messages (user_id, message_id)
 WHERE message_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS messages_thread_idx
    ON mail.messages (user_id, thread_id, received_at ASC);

CREATE INDEX IF NOT EXISTS messages_thread_activity_idx
    ON mail.messages (user_id, thread_id, received_at DESC);

-- ===========================================
-- THREADING HARDENING (mirror of 20260912220000_mail_threads_hardening)
-- ===========================================


-- Three defects in 20260912210000_mail_threads, found by auditing the objects
-- it actually created rather than the SQL that was meant to create them.

-- 1. mail.assign_thread was created SECURITY DEFINER and never had its default
--    PUBLIC execute revoked, unlike every other definer function in this
--    schema. Trigger functions are invoked by the system and do not need the
--    grant, so nothing depends on it being there.
REVOKE ALL ON FUNCTION mail.assign_thread() FROM PUBLIC, anon, authenticated;

-- 2. The trigger trusted a caller-supplied thread_id verbatim. Nothing sets it
--    today, but the rule "a thread belongs to one mailbox" was enforced only by
--    callers behaving; an insert naming another mailbox's thread was accepted
--    and grafted a message into that conversation. Reads stayed scoped by
--    user_id, so this was pollution rather than disclosure. The database now
--    enforces the rule: a supplied thread_id is honoured only if it already
--    exists in this mailbox, otherwise it is resolved from scratch.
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

REVOKE ALL ON FUNCTION mail.assign_thread() FROM PUBLIC, anon, authenticated;

-- ===========================================
-- RECEIVE RULES (mirror of 20261216110711_mail_receive_rules)
-- ===========================================

ALTER TABLE mail.messages
    ADD COLUMN IF NOT EXISTS blocked boolean NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS from_dkim_aligned boolean NOT NULL DEFAULT false;

COMMENT ON COLUMN mail.messages.blocked IS
    'A receive rule held this inbound row back: listed only under Blocked, never emitted as an event.';
COMMENT ON COLUMN mail.messages.from_dkim_aligned IS
    'The MTA hook found a passing DKIM signature whose d= aligns with the From: header domain.';

CREATE INDEX IF NOT EXISTS messages_blocked_idx
    ON mail.messages (user_id, received_at DESC, id DESC)
    WHERE blocked;

CREATE TABLE IF NOT EXISTS mail.receive_rules (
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

CREATE OR REPLACE FUNCTION mail.rule_matches(p_pattern text, p_addr text)
RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT coalesce(p_addr, '') LIKE '%_@_%'
       AND CASE WHEN strpos(p_pattern, '@') > 0
                THEN p_addr = p_pattern
                ELSE right('.' || substring(p_addr FROM '[^@]*$'), length(p_pattern) + 1) = '.' || p_pattern
           END;
$$;

-- A malformed address can hold several @ outside quotes; a domain block reads what follows
-- each of them, while an allow rule (rule_matches) reads only the last.
CREATE OR REPLACE FUNCTION mail.block_matches(p_pattern text, p_addr text)
RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT CASE WHEN strpos(p_pattern, '@') > 0
                THEN coalesce(p_addr = p_pattern, false)
                ELSE EXISTS (
                    SELECT 1
                      FROM unnest((string_to_array(
                               regexp_replace(p_addr, '^\s*"(?:[^"\\]|\\.)*"(?=@)', ''), '@'))[2:]) AS d(domain)
                     WHERE right('.' || d.domain, length(p_pattern) + 1) = '.' || p_pattern)
           END;
$$;

-- Splits the mail hook's comma-joined authors outside quotes. The hook strips stray
-- quotes first; with them, two authors could read as one quoted local part.
CREATE OR REPLACE FUNCTION mail.split_authors(p_header_from text)
RETURNS SETOF text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT btrim(m[1])
      FROM regexp_matches(p_header_from,
                          '(?:^|,)(\s*"(?:[^"\\]|\\.)*"@[^",]*(?=,|$)|[^,]*)', 'g') AS m;
$$;

CREATE OR REPLACE FUNCTION mail.receive_blocked(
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
                  AND (mail.block_matches(r.pattern, p_envelope)
                       OR EXISTS (SELECT 1 FROM mail.split_authors(p_header_from) AS a(addr)
                                  WHERE mail.block_matches(r.pattern, a.addr))))
        OR (EXISTS (SELECT 1 FROM mail.receive_rules AS r
                     WHERE r.user_id = p_user_id AND r.action = 'allow')
            AND NOT (coalesce(p_dkim_aligned, false) AND EXISTS (
                SELECT 1 FROM mail.receive_rules AS r
                 WHERE r.user_id = p_user_id AND r.action = 'allow'
                   AND mail.rule_matches(r.pattern, p_header_from))));
$$;

ALTER FUNCTION mail.rule_matches(text, text) OWNER TO postgres;
ALTER FUNCTION mail.block_matches(text, text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.block_matches(text, text) FROM PUBLIC, anon, authenticated, service_role;
ALTER FUNCTION mail.split_authors(text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.split_authors(text) FROM PUBLIC, anon, authenticated, service_role;
ALTER FUNCTION mail.receive_blocked(uuid, text, text, boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.rule_matches(text, text) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.receive_blocked(uuid, text, text, boolean) FROM PUBLIC, anon, authenticated, service_role;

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

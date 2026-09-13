-- migrate:up

-- Headers cannot always link a conversation. Two cases are already in
-- production: replies sent before message_id was recovered carry no
-- in_reply_to and never will, and a correspondent's client can cite a parent
-- that was never delivered here -- Gmail threading against its own sent copy
-- does exactly that. Both leave one conversation as several rows.
--
-- Real clients fall back to the subject, and so does this: same mailbox, same
-- correspondent, same subject once Re:/Fwd: is stripped, and within thirty
-- days of the neighbouring message. All four are required, because subject
-- alone would merge two unrelated "hi" exchanges with the same person.
--
-- The fallback only ever MERGES. It never moves a message out of a thread its
-- headers established, so a conversation that threads correctly today cannot
-- be split by it.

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

SET LOCAL statement_timeout = '120s';

-- Repair what is already split. Sessions break on a gap longer than thirty
-- days, then every thread represented in a session collapses onto the
-- earliest of them -- whole threads move together, so nothing already grouped
-- by headers is torn apart.
WITH base AS (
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
sessions AS (
    SELECT g.*,
           sum(g.boundary) OVER (PARTITION BY g.user_id, g.peer, g.subj
                                 ORDER BY g.received_at
                                 ROWS UNBOUNDED PRECEDING) AS session_no
      FROM gapped AS g
),
canonical AS (
    SELECT s.user_id, s.peer, s.subj, s.session_no,
           (array_agg(s.thread_id ORDER BY s.received_at ASC, s.id ASC))[1] AS root_thread
      FROM sessions AS s
     GROUP BY s.user_id, s.peer, s.subj, s.session_no
    HAVING count(DISTINCT s.thread_id) > 1
),
moves AS (
    SELECT DISTINCT s.user_id, s.thread_id AS old_thread, c.root_thread
      FROM sessions AS s
      JOIN canonical AS c
        ON c.user_id = s.user_id AND c.peer = s.peer
       AND c.subj = s.subj AND c.session_no = s.session_no
     WHERE s.thread_id <> c.root_thread
)
UPDATE mail.messages AS m
   SET thread_id = moves.root_thread
  FROM moves
 WHERE m.user_id = moves.user_id
   AND m.thread_id = moves.old_thread;

-- migrate:down

DROP INDEX IF EXISTS mail.messages_subject_fallback_idx;

CREATE OR REPLACE FUNCTION mail.assign_thread()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    known boolean;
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

    NEW.thread_id := coalesce(NEW.thread_id, NEW.id);
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION mail.assign_thread() FROM PUBLIC, anon, authenticated;

DROP FUNCTION IF EXISTS mail.peer_addr(text, text, text);
DROP FUNCTION IF EXISTS mail.normalized_subject(text);

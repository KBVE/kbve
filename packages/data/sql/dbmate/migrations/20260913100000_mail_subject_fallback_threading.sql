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

SELECT mail.repair_subject_threads();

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

DROP FUNCTION IF EXISTS mail.repair_subject_threads();
DROP FUNCTION IF EXISTS mail.peer_addr(text, text, text);
DROP FUNCTION IF EXISTS mail.normalized_subject(text);

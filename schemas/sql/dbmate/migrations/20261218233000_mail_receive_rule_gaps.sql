-- migrate:up

-- Receive rules (#403): no rule reads a quoted local part as a domain, a comma
-- inside a quoted local part does not split an author, and the 500-rule cap
-- holds under concurrent calls.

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
CREATE FUNCTION mail.block_matches(p_pattern text, p_addr text)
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
CREATE FUNCTION mail.split_authors(p_header_from text)
RETURNS SETOF text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT btrim(m[1])
      FROM regexp_matches(p_header_from,
                          '(?:^|,)(\s*"(?:[^"\\]|\\.)*"@[^",]*(?=,|$)|[^,]*)', 'g') AS m;
$$;

ALTER FUNCTION mail.block_matches(text, text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.block_matches(text, text) FROM PUBLIC, anon, authenticated, service_role;
ALTER FUNCTION mail.split_authors(text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.split_authors(text) FROM PUBLIC, anon, authenticated, service_role;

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

CREATE OR REPLACE FUNCTION public.herbmail_receive_rule_set(p_action text, p_pattern text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '2s'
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
    -- A snapshot taken before the lock would miss the rules committed while waiting.
    IF current_setting('transaction_isolation') IN ('repeatable read', 'serializable') THEN
        RAISE EXCEPTION 'bad_isolation_level' USING ERRCODE = '25000';
    END IF;
    PERFORM pg_advisory_xact_lock(hashtextextended('mail.receive_rules:' || v_uid::text, 0));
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

-- migrate:down

CREATE OR REPLACE FUNCTION public.herbmail_receive_rule_set(p_action text, p_pattern text)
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

DROP FUNCTION mail.split_authors(text);
DROP FUNCTION mail.block_matches(text, text);

CREATE OR REPLACE FUNCTION mail.rule_matches(p_pattern text, p_addr text)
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

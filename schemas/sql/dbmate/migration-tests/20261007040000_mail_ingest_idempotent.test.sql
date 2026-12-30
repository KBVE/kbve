-- Companion test fixtures for 20261007040000_mail_ingest_idempotent.
-- Run via: ./test-migration.sh 20261007040000_mail_ingest_idempotent
--
-- A redelivery of the same Message-ID must not add rows, must still answer
-- accepted (or Stalwart tempfails forever), and must not stop a recipient who
-- has not yet received it from receiving it. The cap from 20260915090000 has
-- to keep holding through the rewritten wrapper.

-- SEED

DELETE FROM mail.messages
 WHERE from_addr IN ('dup@example.com', 'flood@example.com');

DO $$
DECLARE
    i integer;
BEGIN
    FOR i IN 1..30 LOOP
        INSERT INTO auth.users (id)
        VALUES (('d1000000-0000-4000-8000-' || lpad(i::text, 12, '0'))::uuid)
        ON CONFLICT (id) DO NOTHING;

        INSERT INTO profile.username (user_id, username)
        VALUES (('d1000000-0000-4000-8000-' || lpad(i::text, 12, '0'))::uuid,
                'dupuser' || lpad(i::text, 2, '0'))
        ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;
    END LOOP;
END;
$$;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_headers jsonb := '[["Message-ID", "<retry-1@example.com>"]]'::jsonb;
    v_result  jsonb;
    v_rows    integer;
    v_rcpts   text[] := '{}';
    i         integer;
BEGIN
    -- 1. First delivery lands for both recipients.
    v_result := public.stalwart_ingest('dup@example.com',
        ARRAY['dupuser01@herbmail.com', 'dupuser02@herbmail.com'], 'hi', 'body', v_headers);
    IF jsonb_array_length(v_result -> 'accepted') <> 2 THEN
        RAISE EXCEPTION 'fail: first delivery should accept both, got %', v_result;
    END IF;

    -- 2. The same call again adds nothing and still answers accepted.
    v_result := public.stalwart_ingest('dup@example.com',
        ARRAY['dupuser01@herbmail.com', 'dupuser02@herbmail.com'], 'hi', 'body', v_headers);
    IF jsonb_array_length(v_result -> 'accepted') <> 2 THEN
        RAISE EXCEPTION 'fail: a redelivery must still be accepted, got %', v_result;
    END IF;
    SELECT count(*) INTO v_rows FROM mail.messages WHERE from_addr = 'dup@example.com';
    IF v_rows <> 2 THEN
        RAISE EXCEPTION 'fail: a redelivery must not add rows, have %', v_rows;
    END IF;

    -- 3. A recipient new to this Message-ID still receives it; the others
    --    do not receive it twice.
    v_result := public.stalwart_ingest('dup@example.com',
        ARRAY['dupuser01@herbmail.com', 'dupuser03@herbmail.com', 'nobody99@herbmail.com'],
        'hi', 'body', v_headers);
    IF jsonb_array_length(v_result -> 'accepted') <> 2
       OR NOT (v_result -> 'rejected' ? 'nobody99@herbmail.com') THEN
        RAISE EXCEPTION 'fail: mixed redelivery answered %', v_result;
    END IF;
    SELECT count(*) INTO v_rows FROM mail.messages WHERE from_addr = 'dup@example.com';
    IF v_rows <> 3 THEN
        RAISE EXCEPTION 'fail: only the new recipient should gain a row, have %', v_rows;
    END IF;

    -- 4. No Message-ID, nothing to key on: each call lands.
    PERFORM public.stalwart_ingest('dup@example.com',
        ARRAY['dupuser04@herbmail.com'], 'bare', 'body', '[]'::jsonb);
    PERFORM public.stalwart_ingest('dup@example.com',
        ARRAY['dupuser04@herbmail.com'], 'bare', 'body', '[]'::jsonb);
    SELECT count(*) INTO v_rows
      FROM mail.messages WHERE from_addr = 'dup@example.com' AND subject = 'bare';
    IF v_rows <> 2 THEN
        RAISE EXCEPTION 'fail: mail without a Message-ID must not be dropped, have %', v_rows;
    END IF;

    -- 5. The cap still holds through the rewritten wrapper.
    FOR i IN 1..30 LOOP
        v_rcpts := array_append(v_rcpts, 'dupuser' || lpad(i::text, 2, '0') || '@herbmail.com');
    END LOOP;
    v_result := public.stalwart_ingest('flood@example.com', v_rcpts, 'flood', 'body',
        '[["Message-ID", "<flood-1@example.com>"]]'::jsonb);
    IF jsonb_array_length(v_result -> 'accepted') <> 25
       OR jsonb_array_length(v_result -> 'rejected') <> 5 THEN
        RAISE EXCEPTION 'fail: the cap should still split 25/5, got %', v_result;
    END IF;

    -- 6. An empty envelope is not an error.
    v_result := public.stalwart_ingest('dup@example.com', '{}'::text[], 'e', 'b', v_headers);
    IF jsonb_array_length(v_result -> 'accepted') <> 0 THEN
        RAISE EXCEPTION 'fail: an empty envelope should accept nothing, got %', v_result;
    END IF;

    IF NOT has_function_privilege('service_role',
            'public.stalwart_ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: the hook lost its grant';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    v_rows integer;
BEGIN
    -- Rollback restores the wrapper that inserts on every call.
    PERFORM public.stalwart_ingest('dup@example.com',
        ARRAY['dupuser01@herbmail.com'], 'down', 'body',
        '[["Message-ID", "<retry-1@example.com>"]]'::jsonb);
    SELECT count(*) INTO v_rows
      FROM mail.messages WHERE from_addr = 'dup@example.com' AND subject = 'down';
    IF v_rows <> 1 THEN
        RAISE EXCEPTION 'fail: rollback should insert again, have %', v_rows;
    END IF;
END;
$$;

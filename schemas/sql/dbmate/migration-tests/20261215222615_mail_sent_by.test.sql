-- Companion test fixtures for 20261215222615_mail_sent_by.
-- Run via: ./test-migration.sh 20261215222615_mail_sent_by

-- SEED

DELETE FROM mail.messages WHERE user_id::text LIKE 'a5000000-%';

INSERT INTO auth.users (id) VALUES
    ('a5000000-0000-4000-8000-000000000001')
ON CONFLICT (id) DO NOTHING;
INSERT INTO profile.username (user_id, username) VALUES
    ('a5000000-0000-4000-8000-000000000001', 'sbowner')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, status, from_verified)
VALUES
    ('a5000000-0000-4000-8000-000000000001', 'smtp', 'in', 'ann@example.com',
     'sbowner@herbmail.com', 's', 'b', 'processed', true);

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_owner constant uuid := 'a5000000-0000-4000-8000-000000000001';
    v_r   jsonb;
    v_key uuid;
    v_ses uuid;
    v_in  uuid;
BEGIN
    SELECT id INTO v_in FROM mail.messages WHERE user_id = v_owner AND direction = 'in';
    IF (SELECT sent_by FROM mail.messages WHERE id = v_in) IS DISTINCT FROM 'session' THEN
        RAISE EXCEPTION 'fail: an existing row did not read as session';
    END IF;

    v_r := public.herbmail_outbound_prepare(v_owner, 'ann@example.com', 's', 'b', NULL, 'key');
    IF (v_r->>'ok')::boolean IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'fail: a key send was refused: %', v_r;
    END IF;
    v_key := (v_r->>'id')::uuid;

    v_r := public.herbmail_outbound_prepare(v_owner, 'ann@example.com', 's', 'b');
    IF (v_r->>'ok')::boolean IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'fail: a five-argument send was refused: %', v_r;
    END IF;
    v_ses := (v_r->>'id')::uuid;

    IF mail.message_get(v_owner, v_key)->>'sent_by' IS DISTINCT FROM 'key' THEN
        RAISE EXCEPTION 'fail: message_get lost the key sender';
    END IF;
    IF mail.message_get(v_owner, v_ses)->>'sent_by' IS DISTINCT FROM 'session' THEN
        RAISE EXCEPTION 'fail: the default sender is not session';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM jsonb_array_elements(mail.inbox_list(v_owner, 50, NULL, NULL, 'out')) AS r
         WHERE r->>'id' = v_key::text AND r->>'sent_by' = 'key'
    ) THEN
        RAISE EXCEPTION 'fail: inbox_list lost the key sender';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM jsonb_array_elements(
                   mail.thread_get(v_owner, (SELECT thread_id FROM mail.messages WHERE id = v_key))
                   -> 'messages') AS r
         WHERE r->>'id' = v_key::text AND r->>'sent_by' = 'key'
    ) THEN
        RAISE EXCEPTION 'fail: thread_get lost the key sender';
    END IF;

    BEGIN
        PERFORM public.herbmail_outbound_prepare(v_owner, 'ann@example.com', 's', 'b', NULL, 'robot');
        RAISE EXCEPTION 'fail: an unknown sender kind was stored';
    EXCEPTION WHEN invalid_parameter_value THEN
        NULL;
    END;

    IF has_function_privilege('authenticated',
            'public.herbmail_outbound_prepare(uuid, text, text, text, text, text)', 'EXECUTE')
       OR has_function_privilege('anon',
            'public.herbmail_outbound_prepare(uuid, text, text, text, text, text)', 'EXECUTE')
       OR NOT has_function_privilege('service_role',
            'public.herbmail_outbound_prepare(uuid, text, text, text, text, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: grants';
    END IF;
    IF to_regprocedure('public.herbmail_outbound_prepare(uuid, text, text, text, text)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the five-argument overload is still there';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'mail' AND table_name = 'messages'
                  AND column_name = 'sent_by') THEN
        RAISE EXCEPTION 'fail: down kept sent_by';
    END IF;
    IF to_regprocedure('public.herbmail_outbound_prepare(uuid, text, text, text, text, text)') IS NOT NULL
       OR to_regprocedure('public.herbmail_outbound_prepare(uuid, text, text, text, text)') IS NULL THEN
        RAISE EXCEPTION 'fail: down did not restore the five-argument prepare';
    END IF;
    IF NOT has_function_privilege('service_role',
            'public.herbmail_outbound_prepare(uuid, text, text, text, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down lost the grant';
    END IF;
END $$;

-- Companion test fixtures for 20261130214431_mail_inbound_sender_verified.
-- Run via: ./test-migration.sh 20261130214431_mail_inbound_sender_verified

-- SEED

DELETE FROM mail.messages WHERE message_id LIKE '<sv-%@example.com>';

INSERT INTO auth.users (id) VALUES ('a3000000-0000-4000-8000-000000000001')
ON CONFLICT (id) DO NOTHING;
INSERT INTO profile.username (user_id, username)
VALUES ('a3000000-0000-4000-8000-000000000001', 'svinbox')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_flag boolean;
BEGIN
    -- The live hook does not pass the flag yet: mail still lands, unverified.
    PERFORM public.stalwart_ingest(
        p_from => 'a@example.com', p_recipients => ARRAY['svinbox@herbmail.com'],
        p_subject => 's', p_body => 'b',
        p_headers => '[["Message-ID", "<sv-old@example.com>"]]'::jsonb);
    SELECT from_verified INTO v_flag FROM mail.messages WHERE message_id = '<sv-old@example.com>';
    IF v_flag IS DISTINCT FROM false THEN
        RAISE EXCEPTION 'fail: a call without the flag stored %', v_flag;
    END IF;

    PERFORM public.stalwart_ingest(
        p_from => 'b@example.com', p_recipients => ARRAY['svinbox@herbmail.com'],
        p_subject => 's', p_body => 'b',
        p_headers => '[["Message-ID", "<sv-new@example.com>"]]'::jsonb,
        p_sender_verified => true);
    SELECT from_verified INTO v_flag FROM mail.messages WHERE message_id = '<sv-new@example.com>';
    IF v_flag IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'fail: a verified sender stored %', v_flag;
    END IF;

    IF NOT has_function_privilege('service_role',
            'public.stalwart_ingest(text, text[], text, text, jsonb, boolean)', 'EXECUTE')
       OR has_function_privilege('service_role',
            'mail.ingest(text, text[], text, text, jsonb, boolean)', 'EXECUTE')
       OR has_function_privilege('anon',
            'public.stalwart_ingest(text, text[], text, text, jsonb, boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: grants';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'mail' AND table_name = 'messages'
                  AND column_name = 'from_verified') THEN
        RAISE EXCEPTION 'fail: column still there';
    END IF;
    IF NOT has_function_privilege('service_role',
            'public.stalwart_ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore the five-argument hook entry';
    END IF;
END $$;

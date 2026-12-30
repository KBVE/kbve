-- Companion test fixtures for 20261130202433_mail_ingest_trusts_no_sender_header.
-- Run via: ./test-migration.sh 20261130202433_mail_ingest_trusts_no_sender_header

-- SEED

DELETE FROM mail.messages WHERE message_id LIKE '<ar-forge-%@example.com>';

INSERT INTO auth.users (id) VALUES
    ('a2000000-0000-4000-8000-000000000001'),
    ('a2000000-0000-4000-8000-000000000002')
ON CONFLICT (id) DO NOTHING;
INSERT INTO profile.username (user_id, username) VALUES
    ('a2000000-0000-4000-8000-000000000001', 'arvictim'),
    ('a2000000-0000-4000-8000-000000000002', 'arspoofed')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_result jsonb;
    v_sender uuid;
BEGIN
    v_result := public.stalwart_ingest(
        'arspoofed@herbmail.com', ARRAY['arvictim@herbmail.com'], 'hi', 'body',
        '[["Authentication-Results", "mx.example; spf=pass smtp.mailfrom=herbmail.com"],
          ["Message-ID", "<ar-forge-up@example.com>"]]'::jsonb);
    IF v_result -> 'accepted' <> '["arvictim@herbmail.com"]'::jsonb THEN
        RAISE EXCEPTION 'fail: message not delivered: %', v_result;
    END IF;
    SELECT from_user_id INTO v_sender FROM mail.messages
     WHERE message_id = '<ar-forge-up@example.com>';
    IF v_sender IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a forged spf=pass made the sender a member';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF pg_get_functiondef('mail.ingest(text,text[],text,text,jsonb)'::regprocedure)
       NOT LIKE '%authentication-results%' THEN
        RAISE EXCEPTION 'fail: down did not restore the header check';
    END IF;
END $$;

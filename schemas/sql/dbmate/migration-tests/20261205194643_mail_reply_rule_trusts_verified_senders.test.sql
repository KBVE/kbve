-- Companion test fixtures for 20261205194643_mail_reply_rule_trusts_verified_senders.
-- Run via: ./test-migration.sh 20261205194643_mail_reply_rule_trusts_verified_senders

-- SEED

DELETE FROM mail.messages
 WHERE user_id IN ('a4000000-0000-4000-8000-000000000001',
                   'a4000000-0000-4000-8000-000000000002');

INSERT INTO auth.users (id) VALUES
    ('a4000000-0000-4000-8000-000000000001'),
    ('a4000000-0000-4000-8000-000000000002')
ON CONFLICT (id) DO NOTHING;
INSERT INTO profile.username (user_id, username) VALUES
    ('a4000000-0000-4000-8000-000000000001', 'rrowner'),
    ('a4000000-0000-4000-8000-000000000002', 'rrpeer')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, status, from_verified)
VALUES
    ('a4000000-0000-4000-8000-000000000001', 'smtp', 'in', 'forged@example.com',
     'rrowner@herbmail.com', 's', 'b', 'processed', false),
    ('a4000000-0000-4000-8000-000000000001', 'smtp', 'in', 'real@example.com',
     'rrowner@herbmail.com', 's', 'b', 'processed', true),
    ('a4000000-0000-4000-8000-000000000002', 'smtp', 'out', 'rrpeer@herbmail.com',
     'rrowner@herbmail.com', 's', 'b', 'sent', false);

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_owner constant uuid := 'a4000000-0000-4000-8000-000000000001';
    v_r jsonb;
BEGIN
    v_r := public.herbmail_outbound_prepare(v_owner, 'forged@example.com', 's', 'b');
    IF v_r->>'reason' IS DISTINCT FROM 'not_a_reply' THEN
        RAISE EXCEPTION 'fail: an unverified sender opened a reply: %', v_r;
    END IF;

    v_r := public.herbmail_outbound_prepare(v_owner, 'real@example.com', 's', 'b');
    IF (v_r->>'ok')::boolean IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'fail: a verified sender got no reply: %', v_r;
    END IF;

    v_r := public.herbmail_outbound_prepare(v_owner, 'rrpeer@herbmail.com', 's', 'b');
    IF (v_r->>'ok')::boolean IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'fail: a member who wrote first got no reply: %', v_r;
    END IF;

    v_r := public.herbmail_outbound_prepare('a4000000-0000-4000-8000-000000000002',
                                            'stranger@example.com', 's', 'b');
    IF v_r->>'reason' IS DISTINCT FROM 'not_a_reply' THEN
        RAISE EXCEPTION 'fail: a cold mail went out: %', v_r;
    END IF;

    IF NOT has_function_privilege('service_role',
            'public.herbmail_outbound_prepare(uuid, text, text, text, text)', 'EXECUTE')
       OR has_function_privilege('authenticated',
            'public.herbmail_outbound_prepare(uuid, text, text, text, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: grants';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    v_r jsonb;
BEGIN
    v_r := public.herbmail_outbound_prepare('a4000000-0000-4000-8000-000000000001',
                                            'forged@example.com', 's', 'b');
    IF (v_r->>'ok')::boolean IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'fail: down did not restore the unverified rule: %', v_r;
    END IF;
END $$;

-- Companion test fixtures for 20261206184005_mail_member_reply_proof.
-- Run via: ./test-migration.sh 20261206184005_mail_member_reply_proof

-- SEED

DELETE FROM mail.messages WHERE user_id::text LIKE 'a4000000-%';
DELETE FROM profile.friendships WHERE low_user_id::text LIKE 'a4000000-%';

INSERT INTO auth.users (id) VALUES
    ('a4000000-0000-4000-8000-000000000001'),
    ('a4000000-0000-4000-8000-000000000002'),
    ('a4000000-0000-4000-8000-000000000003'),
    ('a4000000-0000-4000-8000-000000000004'),
    ('a4000000-0000-4000-8000-000000000005')
ON CONFLICT (id) DO NOTHING;
INSERT INTO profile.username (user_id, username) VALUES
    ('a4000000-0000-4000-8000-000000000001', 'rrowner'),
    ('a4000000-0000-4000-8000-000000000002', 'rrpeer'),
    ('a4000000-0000-4000-8000-000000000003', 'rrfriend'),
    ('a4000000-0000-4000-8000-000000000004', 'rrsilent'),
    ('a4000000-0000-4000-8000-000000000005', 'rrheir')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

INSERT INTO profile.friendships (low_user_id, high_user_id, state, requested_by, responded_at)
VALUES ('a4000000-0000-4000-8000-000000000001', 'a4000000-0000-4000-8000-000000000003',
        'accepted', 'a4000000-0000-4000-8000-000000000001', now());

INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, status, from_verified)
VALUES
    -- outside senders: one unchecked, one that passed SPF
    ('a4000000-0000-4000-8000-000000000001', 'smtp', 'in', 'forged@example.com',
     'rrowner@herbmail.com', 's', 'b', 'processed', false),
    ('a4000000-0000-4000-8000-000000000001', 'smtp', 'in', 'Real@Example.com',
     'rrowner@herbmail.com', 's', 'b', 'processed', true),
    -- a member who wrote first: their sent row and the copy that arrived,
    -- whose mark failed
    ('a4000000-0000-4000-8000-000000000002', 'smtp', 'out', 'rrpeer@herbmail.com',
     'rrowner@herbmail.com', 's', 'b', 'failed', false),
    ('a4000000-0000-4000-8000-000000000001', 'smtp', 'in', 'rrpeer@herbmail.com',
     'rrowner@herbmail.com', 's', 'b', 'processed', false),
    -- a member address that passed SPF without any sent row behind it
    ('a4000000-0000-4000-8000-000000000001', 'smtp', 'in', 'rrsilent@herbmail.com',
     'rrowner@herbmail.com', 's', 'b', 'processed', true),
    -- mail the peer sent to rrheir's name before rrheir held it
    ('a4000000-0000-4000-8000-000000000002', 'smtp', 'out', 'rrpeer@herbmail.com',
     'rrheir@herbmail.com', 's', 'b', 'sent', false);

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

    v_r := public.herbmail_outbound_prepare(v_owner, 'rrfriend@herbmail.com', 's', 'b');
    IF (v_r->>'ok')::boolean IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'fail: a friend could not be mailed: %', v_r;
    END IF;

    v_r := public.herbmail_outbound_prepare(v_owner, 'rrsilent@herbmail.com', 's', 'b');
    IF v_r->>'reason' IS DISTINCT FROM 'not_a_reply' THEN
        RAISE EXCEPTION 'fail: an SPF pass stood in for a member''s own mail: %', v_r;
    END IF;

    v_r := public.herbmail_outbound_prepare('a4000000-0000-4000-8000-000000000005',
                                            'rrpeer@herbmail.com', 's', 'b');
    IF v_r->>'reason' IS DISTINCT FROM 'not_a_reply' THEN
        RAISE EXCEPTION 'fail: a name''s new holder inherited its mail: %', v_r;
    END IF;

    v_r := public.herbmail_outbound_prepare('a4000000-0000-4000-8000-000000000004',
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
                                            'rrsilent@herbmail.com', 's', 'b');
    IF (v_r->>'ok')::boolean IS DISTINCT FROM true THEN
        RAISE EXCEPTION 'fail: down did not restore the address-only member rule: %', v_r;
    END IF;
    v_r := public.herbmail_outbound_prepare('a4000000-0000-4000-8000-000000000001',
                                            'forged@example.com', 's', 'b');
    IF v_r->>'reason' IS DISTINCT FROM 'not_a_reply' THEN
        RAISE EXCEPTION 'fail: down went past the verified-sender rule: %', v_r;
    END IF;
END $$;

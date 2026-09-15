-- Companion test fixtures for 20260914130000_mail_definer_owner_grant.
-- Run via: ./test-migration.sh 20260914130000_mail_definer_owner_grant
--
-- This asserts by CALLING the functions, not by inspecting grants. The
-- migration it repairs shipped a test that checked has_function_privilege and
-- passed while ingest and send were both broken -- the grant it asserted on was
-- present, and irrelevant, because the privilege that actually matters is the
-- definer owner's on mail.messages.
--
-- A definer function executes as its owner whatever the caller is, so calling
-- these as supabase_admin still exercises the postgres path. That is the only
-- reason this test can catch the regression at all: the harness connects as
-- supabase_admin, which is a superuser, so anything asserted about the caller
-- would be vacuously true.

-- SEED

DELETE FROM mail.messages
 WHERE user_id = 'b0000000-0000-4000-8000-000000000061';

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000061')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000061', 'granttest-lou')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

-- An inbound message from the address we will reply to, so the reply-only gate
-- in herbmail_outbound_prepare lets the send through to the INSERT we care
-- about. Old enough to be purgeable by the retention check below.
INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, status, received_at)
VALUES
    ('a1000000-0000-4000-8000-000000000001',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'in', 'pen@example.com', 'granttest-lou@herbmail.com',
     'first contact', 'hi', 'processed', now() - interval '120 days');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    lou      constant uuid := 'b0000000-0000-4000-8000-000000000061';
    r        jsonb;
    v_id     uuid;
    v_marked boolean;
    v_rows   bigint;
BEGIN
    -- 1. INSERT through a definer owned by postgres. This is the call that was
    --    failing with "permission denied for table messages".
    r := public.stalwart_ingest(
            'pen@example.com',
            ARRAY['granttest-lou@herbmail.com'],
            'ingest',
            'body',
            '[]'::jsonb);
    IF NOT (r -> 'accepted' ? 'granttest-lou@herbmail.com') THEN
        RAISE EXCEPTION 'fail: ingest did not accept the recipient, got %', r;
    END IF;

    -- 2. The outbound INSERT, reached past the reply-only gate by the seeded
    --    inbound message.
    r := public.herbmail_outbound_prepare(lou, 'pen@example.com', 'reply', 'body', NULL);
    IF (r ->> 'ok')::boolean IS NOT TRUE THEN
        RAISE EXCEPTION 'fail: outbound_prepare refused, got %', r;
    END IF;
    v_id := (r ->> 'id')::uuid;

    -- 3. The UPDATE that records the relay result.
    v_marked := public.herbmail_outbound_mark(v_id, 'sent', '<x@herbmail.com>', NULL);
    IF NOT v_marked THEN
        RAISE EXCEPTION 'fail: outbound_mark did not update the queued row';
    END IF;

    -- 4. The DELETE the retention cron runs. In prod dbmate connects as
    --    postgres, so the scheduled job runs as postgres too -- the same role
    --    the revoke stripped.
    WITH purged AS (
        DELETE FROM mail.messages
         WHERE user_id = lou
           AND received_at < now() - interval '90 days'
        RETURNING id
    )
    SELECT count(*) INTO v_rows FROM purged;
    IF v_rows < 1 THEN
        RAISE EXCEPTION 'fail: retention delete removed nothing';
    END IF;

    -- 5. And the property the previous migration was after is still true.
    IF has_table_privilege('service_role', 'mail.messages', 'SELECT')
       OR has_table_privilege('service_role', 'mail.messages', 'INSERT') THEN
        RAISE EXCEPTION 'fail: service_role regained a direct grant on mail.messages';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    -- Rolling back removes the grant again, which is the broken state -- this
    -- only pins that down undoes exactly what up did.
    IF has_table_privilege('postgres', 'mail.messages', 'INSERT') THEN
        RAISE EXCEPTION 'fail: rollback should have removed the postgres grant';
    END IF;
END;
$$;

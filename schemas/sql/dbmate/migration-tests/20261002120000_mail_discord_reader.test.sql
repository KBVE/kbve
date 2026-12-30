-- Companion test fixtures for 20261002120000_mail_discord_reader.
-- Run via: ./test-migration.sh 20261002120000_mail_discord_reader
--
-- Asserts by calling the function, as 20260914130000's test does: the harness
-- connects as a superuser, so a privilege check on the caller proves nothing,
-- but a definer owned by postgres still runs as postgres.

-- SEED

DELETE FROM mail.messages
 WHERE user_id = 'b0000000-0000-4000-8000-000000000081';

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000081')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000081', 'discordtest-ivy')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

INSERT INTO auth.identities (user_id, provider_id, provider, identity_data)
VALUES ('b0000000-0000-4000-8000-000000000081', '123456789012345678', 'discord', '{}'::jsonb)
ON CONFLICT DO NOTHING;

INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, status)
VALUES ('b0000000-0000-4000-8000-000000000081', 'smtp', 'in', 'pen@example.com',
        'discordtest-ivy@herbmail.com', 'hello from pen', 'a body that must not leave', 'processed');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    r      jsonb;
    before bigint;
    after  bigint;
BEGIN
    SELECT count(*) INTO before FROM mail.discord_reads;

    r := mail_discord.thread_list('123456789012345678', 10);
    IF (r ->> 'linked')::boolean IS NOT TRUE THEN
        RAISE EXCEPTION 'fail: linked discord user read as unlinked, got %', r;
    END IF;
    IF r ->> 'address' <> 'discordtest-ivy@herbmail.com' THEN
        RAISE EXCEPTION 'fail: address, got %', r ->> 'address';
    END IF;
    IF jsonb_array_length(r -> 'threads') <> 1 THEN
        RAISE EXCEPTION 'fail: expected one thread, got %', r -> 'threads';
    END IF;
    IF (r -> 'threads' -> 0) ? 'last_body' THEN
        RAISE EXCEPTION 'fail: a body left the definer';
    END IF;
    IF r -> 'threads' -> 0 ->> 'subject' <> 'hello from pen' THEN
        RAISE EXCEPTION 'fail: subject, got %', r -> 'threads' -> 0;
    END IF;

    r := mail_discord.thread_list('999999999999999999', 10);
    IF (r ->> 'linked')::boolean IS NOT FALSE OR jsonb_array_length(r -> 'threads') <> 0 THEN
        RAISE EXCEPTION 'fail: unknown snowflake, got %', r;
    END IF;

    r := mail_discord.thread_list('not-a-snowflake', 10);
    IF (r ->> 'linked')::boolean IS NOT FALSE THEN
        RAISE EXCEPTION 'fail: malformed id, got %', r;
    END IF;

    -- Both well-formed calls are recorded, the unlinked one included; the
    -- malformed one returns before touching anything.
    SELECT count(*) INTO after FROM mail.discord_reads;
    IF after - before <> 2 THEN
        RAISE EXCEPTION 'fail: expected 2 audit rows, got %', after - before;
    END IF;

    IF NOT has_function_privilege('mail_discord', 'mail_discord.thread_list(text, integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: mail_discord cannot execute its function';
    END IF;
    IF has_function_privilege('service_role', 'mail_discord.thread_list(text, integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role can execute the discord reader';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regclass('mail.discord_reads') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: mail.discord_reads survived down';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'mail_discord') THEN
        RAISE EXCEPTION 'fail: schema mail_discord survived down';
    END IF;
END;
$$;

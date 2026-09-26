-- Companion test fixtures for 20260926120000_profile_ensure_username.
-- Run via: ./test-migration.sh 20260926120000_profile_ensure_username

-- SEED

INSERT INTO auth.users (id, email, raw_user_meta_data)
VALUES
    -- Holds the name eve's seed wants, so eve has to be suffixed.
    ('d0000000-0000-4000-8000-000000000001', 'amy@example.test',
     '{"user_name":"AmyTheRanger"}'::jsonb),
    -- Nothing usable but an email local part.
    ('d0000000-0000-4000-8000-000000000002', 'ben.the.cleric@example.test', '{}'::jsonb),
    -- A handle the banlist refuses.
    ('d0000000-0000-4000-8000-000000000003', 'cal@example.test',
     '{"user_name":"admin"}'::jsonb),
    -- Already named: the function must hand the name back untouched.
    ('d0000000-0000-4000-8000-000000000004', 'dee@example.test',
     '{"user_name":"deeisrenamed"}'::jsonb),
    ('d0000000-0000-4000-8000-000000000005', 'eve@example.test',
     '{"user_name":"taken-already"}'::jsonb)
ON CONFLICT (id) DO UPDATE
    SET email = EXCLUDED.email,
        raw_user_meta_data = EXCLUDED.raw_user_meta_data;

INSERT INTO profile.username (user_id, username)
VALUES
    ('d0000000-0000-4000-8000-000000000001', 'taken-already'),
    ('d0000000-0000-4000-8000-000000000004', 'deekeepsthis')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    amy constant uuid := 'd0000000-0000-4000-8000-000000000001';
    ben constant uuid := 'd0000000-0000-4000-8000-000000000002';
    cal constant uuid := 'd0000000-0000-4000-8000-000000000003';
    dee constant uuid := 'd0000000-0000-4000-8000-000000000004';
    eve constant uuid := 'd0000000-0000-4000-8000-000000000005';
    r   jsonb;
BEGIN
    -- A user who already has one gets it back, and it is not reported as new.
    r := profile.service_ensure_username(dee, NULL);
    IF r->>'username' <> 'deekeepsthis' OR (r->>'created')::boolean THEN
        RAISE EXCEPTION 'fail: an existing username was not returned as-is: %', r;
    END IF;

    -- No provider handle: the email local part, stripped to the allowed set.
    r := profile.service_ensure_username(ben, NULL);
    IF NOT (r->>'created')::boolean THEN
        RAISE EXCEPTION 'fail: ben was not given a username: %', r;
    END IF;
    IF r->>'username' !~ '^[a-z0-9_-]{3,63}$' THEN
        RAISE EXCEPTION 'fail: ben got a name the table would reject: %', r;
    END IF;
    IF r->>'username' NOT LIKE 'benthecleric%' THEN
        RAISE EXCEPTION 'fail: ben''s email local part was not the seed: %', r;
    END IF;

    -- Calling twice is a read the second time.
    r := profile.service_ensure_username(ben, NULL);
    IF (r->>'created')::boolean THEN
        RAISE EXCEPTION 'fail: a second call created a second username: %', r;
    END IF;

    -- A banned seed ends the seed, not the attempt.
    r := profile.service_ensure_username(cal, NULL);
    IF NOT (r->>'created')::boolean OR r->>'username' ~ 'admin' THEN
        RAISE EXCEPTION 'fail: a banned handle was used or refused outright: %', r;
    END IF;

    -- A taken seed is suffixed rather than failing, and does not steal the row.
    r := profile.service_ensure_username(eve, NULL);
    IF r->>'username' NOT LIKE 'taken-already-%' THEN
        RAISE EXCEPTION 'fail: eve did not keep her seed as a prefix: %', r;
    END IF;
    IF (SELECT username FROM profile.username WHERE user_id = amy) <> 'taken-already' THEN
        RAISE EXCEPTION 'fail: amy lost her username to eve';
    END IF;

    -- The proxy is the one an end user reaches, and it needs a session.
    BEGIN
        PERFORM set_config('request.jwt.claims', NULL, true);
        PERFORM profile.proxy_ensure_username();
        RAISE EXCEPTION 'fail: proxy_ensure_username ran without a session';
    EXCEPTION
        WHEN sqlstate '28000' THEN NULL;
    END;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'profile'
          AND p.proname IN ('proxy_ensure_username', 'service_ensure_username', 'username_seed')
    ) THEN
        RAISE EXCEPTION 'fail: rollback left an ensure-username function behind';
    END IF;

    -- Names handed out before the rollback are user data and stay.
    IF NOT EXISTS (
        SELECT 1 FROM profile.username
        WHERE user_id = 'd0000000-0000-4000-8000-000000000002'
    ) THEN
        RAISE EXCEPTION 'fail: rollback deleted a username it did not create';
    END IF;
END;
$$;

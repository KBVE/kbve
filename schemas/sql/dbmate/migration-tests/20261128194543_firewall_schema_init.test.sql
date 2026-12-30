-- Companion test fixtures for 20261128194543_firewall_schema_init.
-- Run via: ./test-migration.sh 20261128194543_firewall_schema_init
--
-- The claims under test: subjects are stored one way; only a moderator or a
-- system actor bans; the strongest ban in force decides, a range holds its
-- addresses, and an expired or revoked ban is none; service_role cannot write
-- the tables or rewrite the log but bans through the RPCs; an address ban is
-- global, no wider than a /16 or /48, and found through its index; the version
-- steps once per transaction and a caller cannot skip it; the banlist's profanity and slur rows are seeded, regex
-- ones verbatim, and its reserved rows are not.
-- After down the schema is gone and the banlist is untouched.

-- SEED

CREATE TABLE IF NOT EXISTS profile.username_banlist (
    id bigserial PRIMARY KEY,
    pattern text NOT NULL UNIQUE,
    description text,
    is_active boolean NOT NULL DEFAULT true,
    category text NOT NULL DEFAULT 'reserved'
);
INSERT INTO profile.username_banlist (pattern, category) VALUES
    ('fwtestcurse', 'profanity'),
    ('fwtest(slur)+', 'slur'),
    ('fwtest\Sx', 'slur'),
    ('fwtestadmin', 'reserved')
ON CONFLICT (pattern) DO NOTHING;

INSERT INTO auth.users (id) VALUES
    ('b0000000-0000-4000-8000-000000000271'),
    ('b0000000-0000-4000-8000-000000000272'),
    ('b0000000-0000-4000-8000-000000000273')
ON CONFLICT (id) DO NOTHING;
INSERT INTO staff.members (user_id, permissions) VALUES
    ('b0000000-0000-4000-8000-000000000271', x'00000002'::int),
    ('b0000000-0000-4000-8000-000000000272', x'00000101'::int)
ON CONFLICT (user_id) DO UPDATE SET permissions = excluded.permissions;

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF firewall.canonical_subject('ip', '::ffff:198.51.100.7') IS DISTINCT FROM '198.51.100.7'
       OR firewall.canonical_subject('ip', '203.0.113.77/24') IS DISTINCT FROM '203.0.113.0/24'
       OR firewall.canonical_subject('ip', '2001:DB8:0:0::1') IS DISTINCT FROM '2001:db8::1'
       OR firewall.canonical_subject('user', 'B0000000-0000-4000-8000-000000000273')
          IS DISTINCT FROM 'b0000000-0000-4000-8000-000000000273'
       OR firewall.canonical_subject('nick', 'Bob') IS DISTINCT FROM 'bob'
       OR firewall.canonical_subject('steam', '76561197960287930') IS DISTINCT FROM '76561197960287930'
       OR firewall.canonical_subject('steam', '18446744073709551615') IS NULL
       OR firewall.canonical_subject('steam', '18446744073709551616') IS NOT NULL
       OR firewall.canonical_subject('steam', '076561197960287930') IS NOT NULL
       OR firewall.canonical_subject('ip', 'not an address') IS NOT NULL
       OR firewall.canonical_subject('user', 'nope') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a subject is not spelled one way';
    END IF;
END $$;

DO $$
DECLARE
    words int;
BEGIN
    SELECT count(*) INTO words FROM firewall.words WHERE pattern LIKE 'fwtest%';
    IF words IS DISTINCT FROM 3 THEN
        RAISE EXCEPTION 'fail: % banlist rows seeded, want the profanity and slur ones', words;
    END IF;
    IF (SELECT match_kind FROM firewall.words WHERE pattern = 'fwtestcurse') IS DISTINCT FROM 'substring'
       OR (SELECT match_kind FROM firewall.words WHERE pattern = 'fwtest(slur)+') IS DISTINCT FROM 'regex'
       OR NOT EXISTS (SELECT 1 FROM firewall.words WHERE pattern = 'fwtest\Sx')
       OR NOT EXISTS (SELECT 1 FROM firewall.words WHERE category = 'link') THEN
        RAISE EXCEPTION 'fail: seeded rules have the wrong kind';
    END IF;
    IF (SELECT count(*) FROM firewall.actions WHERE kind = 'word_add')
       <> (SELECT count(*) FROM firewall.words) THEN
        RAISE EXCEPTION 'fail: a seeded rule has no audit row';
    END IF;
END $$;

DO $$
DECLARE
    moderator constant text := 'b0000000-0000-4000-8000-000000000271';
    viewer constant text := 'b0000000-0000-4000-8000-000000000272';
    target constant text := 'B0000000-0000-4000-8000-000000000273';
    refused boolean := false;
    v0 bigint;
    ban firewall.bans;
    tail firewall.bans;
    gone firewall.bans;
    wide text;
BEGIN
    BEGIN
        PERFORM firewall.service_ban(viewer, 'user', target, 'chat', 'ban', 'no');
    EXCEPTION WHEN insufficient_privilege THEN
        refused := true;
    END;
    IF NOT refused THEN
        RAISE EXCEPTION 'fail: a dashboard viewer banned someone';
    END IF;

    SELECT version INTO v0 FROM firewall.state;
    PERFORM set_config('firewall.bumped_in', txid_current()::text, true);
    ban := firewall.service_ban(moderator, 'user', target, 'chat', 'mute', 'spam');
    tail := firewall.service_ban('system:rareicon', 'user', target, 'global', 'ban', 'cheat',
                                 'cheating', 3600);
    IF (SELECT version FROM firewall.state) IS DISTINCT FROM v0 + 1 THEN
        RAISE EXCEPTION 'fail: two bans in one transaction stepped the version % times',
            (SELECT version FROM firewall.state) - v0;
    END IF;
    IF ban.subject IS DISTINCT FROM lower(target) THEN
        RAISE EXCEPTION 'fail: the ban kept the caller''s spelling';
    END IF;
    IF firewall.ban_effect('user', target, 'chat') IS DISTINCT FROM 'ban'
       OR NOT firewall.is_banned('user', target, 'forum') THEN
        RAISE EXCEPTION 'fail: the global ban does not decide';
    END IF;

    PERFORM firewall.service_ban(moderator, 'ip', '203.0.113.0/24', 'global', 'mute', 'range');
    IF firewall.ban_effect('ip', '::ffff:203.0.113.9', 'chat') IS DISTINCT FROM 'mute'
       OR firewall.ban_effect('ip', '203.0.113.9', 'forum') IS DISTINCT FROM 'mute'
       OR firewall.ban_effect('ip', '203.0.114.9', 'chat') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: an address is not held by its range';
    END IF;
    refused := false;
    BEGIN
        PERFORM firewall.service_ban(moderator, 'ip', '198.51.100.1', 'chat', 'ban', 'one surface');
    EXCEPTION WHEN check_violation THEN
        refused := true;
    END;
    IF NOT refused THEN
        RAISE EXCEPTION 'fail: an address ban was kept to one surface';
    END IF;
    refused := false;
    BEGIN
        PERFORM firewall.service_ban(moderator, 'ip', '0.0.0.0/0', 'global', 'ban', 'everyone');
    EXCEPTION WHEN check_violation THEN
        refused := true;
    END;
    IF NOT refused THEN
        RAISE EXCEPTION 'fail: one range banned every address';
    END IF;
    FOREACH wide IN ARRAY ARRAY['::/0', '10.0.0.0/15', '2001:db8::/47'] LOOP
        refused := false;
        BEGIN
            PERFORM firewall.service_ban(moderator, 'ip', wide, 'global', 'ban', 'too wide');
        EXCEPTION WHEN check_violation THEN
            refused := true;
        END;
        IF NOT refused THEN
            RAISE EXCEPTION 'fail: % was banned whole', wide;
        END IF;
    END LOOP;
    PERFORM firewall.service_ban(moderator, 'ip', '10.0.0.0/16', 'global', 'ban', 'widest v4');
    PERFORM firewall.service_ban(moderator, 'ip', '2001:db8::/48', 'global', 'ban', 'widest v6');
    IF NOT firewall.is_banned('ip', '10.0.200.1', 'chat')
       OR NOT firewall.is_banned('ip', '2001:db8:0:1::5', 'chat') THEN
        RAISE EXCEPTION 'fail: the widest allowed range does not hold its addresses';
    END IF;

    gone := firewall.service_ban(moderator, 'ip', '192.0.2.0/24', 'global', 'ban', 'appealed');
    PERFORM firewall.service_unban(moderator, gone.id, 'appeal');
    INSERT INTO firewall.bans (subject_kind, subject, surface, effect, reason, created_by,
                               created_at, expires_at)
    VALUES ('ip', '198.18.0.0/24', 'global', 'ban', 'old', 'system:test',
            now() - interval '2 days', now() - interval '1 day');
    IF firewall.ban_effect('ip', '192.0.2.5', 'chat') IS NOT NULL
       OR firewall.ban_effect('ip', '198.18.0.5', 'chat') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a revoked or expired address ban still applies';
    END IF;

    PERFORM firewall.service_unban(moderator, tail.id, 'appeal');
    IF firewall.ban_effect('user', target, 'forum') IS NOT NULL
       OR firewall.ban_effect('user', target, 'chat') IS DISTINCT FROM 'mute' THEN
        RAISE EXCEPTION 'fail: a revoked ban still applies';
    END IF;
    INSERT INTO firewall.bans (subject_kind, subject, surface, effect, reason, created_by,
                               created_at, expires_at)
    VALUES ('nick', 'gone', 'chat', 'ban', 'old', 'system:test',
            now() - interval '2 days', now() - interval '1 day');
    IF firewall.ban_effect('nick', 'Gone', 'chat') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: an expired ban still applies';
    END IF;
END $$;

DO $$
DECLARE
    refused int := 0;
BEGIN
    BEGIN
        UPDATE firewall.actions SET reason = 'rewritten';
    EXCEPTION WHEN insufficient_privilege THEN
        refused := refused + 1;
    END;
    EXECUTE 'SET LOCAL ROLE service_role';
    BEGIN
        INSERT INTO firewall.bans (subject_kind, subject, surface, effect, reason, created_by)
        VALUES ('nick', 'x', 'chat', 'ban', 'direct', 'system:test');
    EXCEPTION WHEN insufficient_privilege THEN
        refused := refused + 1;
    END;
    BEGIN
        UPDATE firewall.state SET changed_in = pg_current_xact_id();
    EXCEPTION WHEN insufficient_privilege THEN
        refused := refused + 1;
    END;
    PERFORM firewall.service_ban('system:test', 'nick', 'x', 'chat', 'ban', 'through the rpc');
    EXECUTE 'RESET ROLE';
    IF firewall.ban_effect('nick', 'x', 'chat') IS DISTINCT FROM 'ban' THEN
        RAISE EXCEPTION 'fail: service_role cannot ban through the rpc';
    END IF;
    IF refused <> 3 THEN
        RAISE EXCEPTION 'fail: % of 3 direct writes refused', refused;
    END IF;
    BEGIN
        INSERT INTO firewall.bans (subject_kind, subject, surface, effect, reason, created_by)
        VALUES ('nick', 'Upper', 'chat', 'ban', 'miscased', 'system:test');
        RAISE EXCEPTION 'fail: a nick was stored in its caller''s case';
    EXCEPTION WHEN check_violation THEN
        NULL;
    END;
    BEGIN
        INSERT INTO firewall.words (pattern, match_kind, category, action, surfaces, created_by)
        VALUES ('fwtestnull', 'word', 'spam', 'block', '{chat,NULL}', 'system:test');
        RAISE EXCEPTION 'fail: a NULL surface was stored';
    EXCEPTION WHEN check_violation THEN
        NULL;
    END;
    BEGIN
        INSERT INTO firewall.words (pattern, match_kind, category, action, exceptions, created_by)
        VALUES ('fwtestnull', 'word', 'spam', 'block', '{ok,NULL}', 'system:test');
        RAISE EXCEPTION 'fail: a NULL exception was stored';
    EXCEPTION WHEN check_violation THEN
        NULL;
    END;
END $$;

DO $$
DECLARE
    line text;
    plan text := '';
BEGIN
    SET LOCAL enable_seqscan = off;
    FOR line IN EXECUTE 'EXPLAIN SELECT 1 FROM firewall.bans b WHERE b.addr >>= ''203.0.113.9''::inet
                          AND b.addr IS NOT NULL AND b.revoked_at IS NULL' LOOP
        plan := plan || line;
    END LOOP;
    IF position('bans_addr_in_force' IN plan) = 0 THEN
        RAISE EXCEPTION 'fail: an address lookup skips its index: %', plan;
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regnamespace('firewall') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the firewall schema survived down';
    END IF;
    IF (SELECT count(*) FROM profile.username_banlist WHERE pattern LIKE 'fwtest%') IS DISTINCT FROM 4 THEN
        RAISE EXCEPTION 'fail: down touched the username banlist';
    END IF;
END $$;

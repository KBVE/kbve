-- Companion test fixtures for 20261205211701_firewall_publisher_reader.
-- Run via: ./test-migration.sh 20261205211701_firewall_publisher_reader
--
-- The claims under test: firewall_publisher reads every rule table and the
-- version through RLS, and cannot read the audit log, write a rule, step the
-- version or ban. After down it reads nothing.

-- SEED

-- ASSERT_AFTER_UP

DO $$
DECLARE
    n bigint;
BEGIN
    SET LOCAL ROLE firewall_publisher;
    SELECT count(*) INTO n FROM firewall.words;
    IF n = 0 THEN
        RAISE EXCEPTION 'fail: firewall_publisher sees no word rows through RLS';
    END IF;
    SELECT count(*) INTO n FROM firewall.state;
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: firewall_publisher sees % state rows', n;
    END IF;
    PERFORM count(*) FROM firewall.bans;
    PERFORM count(*) FROM firewall.limits;
    PERFORM count(*) FROM firewall.limit_steps;
    RESET ROLE;
END $$;

DO $$
BEGIN
    SET LOCAL ROLE firewall_publisher;
    BEGIN
        PERFORM reason FROM firewall.bans;
        RAISE EXCEPTION 'fail: firewall_publisher read why a ban was made';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        PERFORM count(*) FROM firewall.actions;
        RAISE EXCEPTION 'fail: firewall_publisher read the audit log';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        INSERT INTO firewall.words (pattern, match_kind, category, action, created_by)
        VALUES ('fwpubtest', 'word', 'spam', 'flag', 'system:test');
        RAISE EXCEPTION 'fail: firewall_publisher wrote a word rule';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        UPDATE firewall.state SET version = version + 1;
        RAISE EXCEPTION 'fail: firewall_publisher stepped the version';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        PERFORM firewall.service_ban('system:test', 'nick', 'fwpubtest', 'chat', 'mute', 'test', NULL, NULL);
        RAISE EXCEPTION 'fail: firewall_publisher banned';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    RESET ROLE;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF has_schema_privilege('firewall_publisher', 'firewall', 'USAGE')
       OR has_column_privilege('firewall_publisher', 'firewall.bans', 'subject', 'SELECT')
       OR has_table_privilege('firewall_publisher', 'firewall.words', 'SELECT') THEN
        RAISE EXCEPTION 'fail: firewall_publisher still reads the firewall schema after down';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_policies WHERE schemaname = 'firewall'
                AND policyname = 'firewall_publisher_read') THEN
        RAISE EXCEPTION 'fail: firewall_publisher_read policies left after down';
    END IF;
END $$;

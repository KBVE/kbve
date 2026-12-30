-- Companion test fixtures for 20261205212406_firewall_username_regexes_leave_chat.
-- Run via: ./test-migration.sh 20261205212406_firewall_username_regexes_leave_chat
--
-- The claims under test: seeded profanity and slur regexes leave chat and keep
-- profile, with a log row each; plain words, link markers and a staff-made
-- regex on chat stay as they were. Down puts the moved rows back on chat.

-- SEED

INSERT INTO firewall.words (pattern, match_kind, category, action, surfaces, created_by) VALUES
    ('fwre(g)+x', 'regex', 'profanity', 'block', '{chat,profile}', 'system:dbmate'),
    ('fwplainword', 'substring', 'profanity', 'block', '{chat,profile}', 'system:dbmate'),
    ('fwstaff(x)+', 'regex', 'profanity', 'block', '{chat}', 'system:test')
ON CONFLICT ON CONSTRAINT words_pattern_once DO UPDATE
    SET category = excluded.category, surfaces = excluded.surfaces, created_by = excluded.created_by;

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF (SELECT surfaces::text[] FROM firewall.words WHERE pattern = 'fwre(g)+x') <> '{profile}' THEN
        RAISE EXCEPTION 'fail: a seeded username regex is still on chat';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM firewall.actions a JOIN firewall.words w ON a.target = w.id::text
                    WHERE w.pattern = 'fwre(g)+x' AND a.kind = 'word_change') THEN
        RAISE EXCEPTION 'fail: the move was not logged';
    END IF;
    IF (SELECT surfaces::text[] FROM firewall.words WHERE pattern = 'fwplainword') <> '{chat,profile}'
       OR (SELECT surfaces::text[] FROM firewall.words WHERE pattern = 'fwstaff(x)+') <> '{chat}'
       OR NOT EXISTS (SELECT 1 FROM firewall.words WHERE category = 'link' AND 'chat' = ANY (surfaces::text[])) THEN
        RAISE EXCEPTION 'fail: a row that is not a seeded username regex was moved';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF (SELECT surfaces::text[] FROM firewall.words WHERE pattern = 'fwre(g)+x') <> '{chat,profile}' THEN
        RAISE EXCEPTION 'fail: down did not put the regex back on chat';
    END IF;
    IF (SELECT surfaces::text[] FROM firewall.words WHERE pattern = 'fwstaff(x)+') <> '{chat}' THEN
        RAISE EXCEPTION 'fail: down touched a staff row';
    END IF;
END $$;

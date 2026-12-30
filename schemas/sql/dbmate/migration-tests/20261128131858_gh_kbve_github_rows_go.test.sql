-- Companion test fixtures for 20261128131858_gh_kbve_github_rows_go.
-- Run via: ./test-migration.sh 20261128131858_gh_kbve_github_rows_go
--
-- After up: KBVE/kbve (any case) issues, events, mirrors and audit rows are gone; another
-- GitHub repo of the same owner and the GitLab kbve/workspace rows stay.

-- SEED
DELETE FROM gh.requeue_audit WHERE owner IN ('KBVE', 'kbve') AND number = 990001;
DELETE FROM gh.comment_mirror WHERE discord_message_id IN (990000000000000001, 990000000000000002, 990000000000000003);
DELETE FROM gh.issue WHERE number = 990001;

INSERT INTO gh.issue (owner, repo, number, title, state, html_url, github_created_at, github_updated_at,
                      discord_guild_id, discord_channel_id, discord_thread_id)
VALUES
    ('KBVE', 'kbve',      990001, 'gone',        'open', 'https://github.com/KBVE/kbve/issues/990001', now(), now(), 1, 2, 3),
    ('kbve', 'KBVE',      990001, 'case gone',   'open', 'https://github.com/kbve/KBVE/issues/990001', now(), now(), NULL, NULL, NULL),
    ('KBVE', 'other',     990001, 'stays',       'open', 'https://github.com/KBVE/other/issues/990001', now(), now(), NULL, NULL, NULL),
    ('kbve', 'workspace', 990001, 'gitlab stays','open', 'https://gitlab.com/kbve/workspace/-/issues/990001', now(), now(), 1, 2, 4);

INSERT INTO gh.issue_event (owner, repo, number, event_type, payload)
VALUES
    ('KBVE', 'kbve',      990001, 'opened', '{}'),
    ('KBVE', 'kbve',      990001, 'commented', '{}'),
    ('kbve', 'KBVE',      990001, 'opened', '{}'),
    ('KBVE', 'other',     990001, 'opened', '{}'),
    ('kbve', 'workspace', 990001, 'opened', '{}');

INSERT INTO gh.comment_mirror (discord_message_id, discord_channel_id, owner, repo, number, direction, github_comment_id)
VALUES
    (990000000000000001, 3, 'KBVE', 'kbve',      990001, 'github_to_discord', 990000000001),
    (990000000000000002, 3, 'KBVE', 'other',     990001, 'github_to_discord', 990000000002),
    (990000000000000003, 4, 'kbve', 'workspace', 990001, 'discord_to_github', 990000000003);

INSERT INTO gh.requeue_audit (issue_event_id, repo_key, owner, repo, number, event_type, repos, old_state, old_attempts)
VALUES
    (1, 'kbve/kbve',      'KBVE', 'kbve',      990001, 'opened', ARRAY['kbve/kbve'], 3, 1),
    (1, 'kbve/other',     'KBVE', 'other',     990001, 'opened', ARRAY['kbve/other'], 3, 1),
    (1, 'kbve/workspace', 'kbve', 'workspace', 990001, 'opened', ARRAY['kbve/workspace'], 3, 1);

-- ASSERT_AFTER_UP
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM gh.issue WHERE lower(owner) = 'kbve' AND lower(repo) = 'kbve') THEN
        RAISE EXCEPTION 'fail: KBVE/kbve issue survived';
    END IF;
    IF EXISTS (SELECT 1 FROM gh.issue_event WHERE owner = 'KBVE' AND repo = 'kbve') THEN
        RAISE EXCEPTION 'fail: KBVE/kbve event survived';
    END IF;
    IF EXISTS (SELECT 1 FROM gh.comment_mirror WHERE owner = 'KBVE' AND repo = 'kbve') THEN
        RAISE EXCEPTION 'fail: KBVE/kbve mirror survived';
    END IF;
    IF EXISTS (SELECT 1 FROM gh.requeue_audit WHERE owner = 'KBVE' AND repo = 'kbve') THEN
        RAISE EXCEPTION 'fail: KBVE/kbve audit survived';
    END IF;
    IF (SELECT count(*) FROM gh.issue WHERE number = 990001) <> 2 THEN
        RAISE EXCEPTION 'fail: KBVE/other or kbve/workspace issue lost';
    END IF;
    IF (SELECT count(*) FROM gh.issue_event WHERE number = 990001) <> 2 THEN
        RAISE EXCEPTION 'fail: KBVE/other or kbve/workspace event lost';
    END IF;
    IF (SELECT count(*) FROM gh.comment_mirror WHERE number = 990001) <> 2 THEN
        RAISE EXCEPTION 'fail: KBVE/other or kbve/workspace mirror lost';
    END IF;
    IF (SELECT count(*) FROM gh.requeue_audit WHERE number = 990001) <> 2 THEN
        RAISE EXCEPTION 'fail: KBVE/other or kbve/workspace audit lost';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN
DO $$
BEGIN
    IF (SELECT count(*) FROM gh.issue WHERE number = 990001) <> 2 THEN
        RAISE EXCEPTION 'fail: down touched surviving issues';
    END IF;
END $$;
DELETE FROM gh.requeue_audit WHERE number = 990001;
DELETE FROM gh.comment_mirror WHERE number = 990001;
DELETE FROM gh.issue WHERE number = 990001;

-- migrate:up

-- The kbve server's issues come from GitLab kbve/workspace (#158). GitHub
-- KBVE/kbve's cached issues, their events and the comment mirrors go, after
-- the bot's GH_SYNC_PURGE_REPOS run has deleted their forum threads. Other
-- GitHub repos and every GitLab row are untouched.
DELETE FROM gh.requeue_audit WHERE lower(owner) = 'kbve' AND lower(repo) = 'kbve';
DELETE FROM gh.comment_mirror WHERE lower(owner) = 'kbve' AND lower(repo) = 'kbve';
DELETE FROM gh.issue WHERE lower(owner) = 'kbve' AND lower(repo) = 'kbve';

-- migrate:down

-- The rows are a cache of GitHub; gh-backfill rebuilds them if KBVE/kbve is routed again.
SELECT 1;

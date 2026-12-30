-- migrate:up

-- ============================================================
-- FORUM — moderation kinds for taking a thread out of a space it is
-- listed in, and putting it back.
--
-- On their own because a value added by ALTER TYPE cannot be used in
-- the transaction that adds it; 20261027120100 is the first user.
--
-- Source of truth: schemas/sql/schema/forum/forum_core.sql
-- Depends on: 20260503210000
-- ============================================================

ALTER TYPE forum.moderation_action_kind ADD VALUE IF NOT EXISTS 'thread_unlist';
ALTER TYPE forum.moderation_action_kind ADD VALUE IF NOT EXISTS 'thread_relist';

-- migrate:down

-- Postgres cannot drop an enum value. Both are unused once
-- 20261027120100 is rolled back, so they are left in place.
SELECT 1;

-- Companion test fixtures for 20261119130000_cascades_past_append_only.
-- Run via: ./test-migration.sh 20261119130000_cascades_past_append_only
--
-- After up: deleting a dungeon profile takes its runs with it, a run still
-- cannot be deleted or edited directly, and the staff audit log no longer
-- follows auth.users. After down: the guard refuses the cascade again
-- and the audit log's foreign keys are back.

-- SEED

-- ASSERT_AFTER_UP

DO $$
BEGIN
    INSERT INTO discordsh.dungeon_profiles (discord_id, discord_name) VALUES (900000000000000001, 'permadeath-test')
        ON CONFLICT (discord_id) DO NOTHING;
    INSERT INTO discordsh.dungeon_runs (discord_id, outcome) VALUES (900000000000000001, 1);

    BEGIN
        DELETE FROM discordsh.dungeon_runs WHERE discord_id = 900000000000000001;
        RAISE EXCEPTION 'fail: a run was deleted directly';
    EXCEPTION WHEN check_violation THEN
        NULL;
    END;

    IF discordsh.service_delete_profile(900000000000000001) <> 1 THEN
        RAISE EXCEPTION 'fail: service_delete_profile did not delete the profile';
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.dungeon_runs WHERE discord_id = 900000000000000001) THEN
        RAISE EXCEPTION 'fail: the profile''s runs outlived it';
    END IF;
END
$$;

-- Deleting a user is still blocked by wallet.account (every user has one),
-- so this proves the audit log no longer stands in the way rather than
-- deleting one: nothing on it references auth.users any more.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = 'staff.audit_log'::regclass
          AND contype = 'f'
          AND confrelid = 'auth.users'::regclass
    ) THEN
        RAISE EXCEPTION 'fail: staff.audit_log still follows auth.users';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid = 'staff.audit_log'::regclass AND conname = 'audit_log_target_id_fkey')
       OR NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid = 'staff.audit_log'::regclass AND conname = 'audit_log_actor_id_fkey') THEN
        RAISE EXCEPTION 'fail: down did not restore the audit log foreign keys';
    END IF;

    INSERT INTO discordsh.dungeon_profiles (discord_id, discord_name) VALUES (900000000000000002, 'permadeath-test-2')
        ON CONFLICT (discord_id) DO NOTHING;
    INSERT INTO discordsh.dungeon_runs (discord_id, outcome) VALUES (900000000000000002, 1);
    BEGIN
        PERFORM discordsh.service_delete_profile(900000000000000002);
        RAISE EXCEPTION 'fail: down still lets the cascade through';
    EXCEPTION WHEN check_violation THEN
        NULL;
    END;
END
$$;

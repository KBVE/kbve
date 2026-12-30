-- Companion test fixtures for 20261119230000_index_foreign_keys.
-- Run via: ./test-migration.sh 20261119230000_index_foreign_keys
--
-- After up: every foreign key in our schemas has an index leading with its
-- columns (the advisor's unindexed_foreign_keys rule), windmill and forgejo
-- excepted. After down: the added indexes are gone again.

-- SEED

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_missing TEXT;
BEGIN
    SELECT string_agg(format('%s.%s', con.conrelid::regclass, con.conname), ', ') INTO v_missing
      FROM pg_constraint con
      JOIN pg_namespace n ON n.oid = con.connamespace
     WHERE con.contype = 'f'
       AND n.nspname IN ('discordsh', 'forum', 'inventory', 'jobboard', 'mail', 'mc', 'meme',
                         'ows', 'referral', 'rentearth', 'staff', 'store', 'wallet')
       AND NOT EXISTS (
           SELECT 1 FROM pg_index i
            WHERE i.indrelid = con.conrelid
              AND (i.indkey::int2[])[0:array_length(con.conkey, 1) - 1] @> con.conkey
              AND (i.indkey::int2[])[0:array_length(con.conkey, 1) - 1] <@ con.conkey
       );
    IF v_missing IS NOT NULL THEN
        RAISE EXCEPTION 'fail: foreign keys without a leading index: %', v_missing;
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regclass('referral.click_target_slug_fkey_idx') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: down left referral.click_target_slug_fkey_idx';
    END IF;
END
$$;

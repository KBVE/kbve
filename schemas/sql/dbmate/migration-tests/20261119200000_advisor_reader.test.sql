-- Companion test fixtures for 20261119200000_advisor_reader.
-- Run via: ./test-migration.sh 20261119200000_advisor_reader
--
-- After up: advisor_reader exists with no power beyond reading, reaches the
-- storage schema, and (where storage-api has made storage.buckets) sees public
-- buckets and only them. After down: storage is closed to it again.

-- SEED

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = 'advisor_reader'
          AND NOT rolsuper AND NOT rolcreatedb AND NOT rolcreaterole
          AND NOT rolbypassrls AND NOT rolreplication
    ) THEN
        RAISE EXCEPTION 'fail: advisor_reader is missing or holds more than read';
    END IF;
    IF NOT has_schema_privilege('advisor_reader', 'storage', 'USAGE') THEN
        RAISE EXCEPTION 'fail: advisor_reader cannot reach the storage schema';
    END IF;
    IF to_regclass('storage.buckets') IS NOT NULL THEN
        IF NOT has_column_privilege('advisor_reader', 'storage.buckets', 'public', 'SELECT') THEN
            RAISE EXCEPTION 'fail: advisor_reader cannot read storage.buckets.public';
        END IF;
        IF has_table_privilege('advisor_reader', 'storage.buckets', 'SELECT') THEN
            RAISE EXCEPTION 'fail: advisor_reader reads every column of storage.buckets';
        END IF;
        IF NOT EXISTS (SELECT 1 FROM pg_policies
                       WHERE schemaname = 'storage' AND tablename = 'buckets'
                         AND policyname = 'advisor_reader_public_buckets') THEN
            RAISE EXCEPTION 'fail: no policy lets advisor_reader see public buckets';
        END IF;
    END IF;
    IF has_schema_privilege('advisor_reader', 'auth', 'USAGE')
       OR has_table_privilege('advisor_reader', 'auth.users', 'SELECT') THEN
        RAISE EXCEPTION 'fail: advisor_reader reaches auth';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF has_schema_privilege('advisor_reader', 'storage', 'USAGE') THEN
        RAISE EXCEPTION 'fail: down left advisor_reader USAGE on storage';
    END IF;
    IF to_regclass('storage.buckets') IS NOT NULL
       AND EXISTS (SELECT 1 FROM pg_policies
                   WHERE schemaname = 'storage' AND tablename = 'buckets'
                     AND policyname = 'advisor_reader_public_buckets') THEN
        RAISE EXCEPTION 'fail: down left the advisor_reader bucket policy';
    END IF;
END
$$;

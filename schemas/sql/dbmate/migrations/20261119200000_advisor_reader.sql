-- migrate:up

-- The supabase-advisor CronJob (kube/kilobase/manifests/supabase-advisor.yaml)
-- runs Supabase's splinter (schemas/sql/advisor) as advisor_reader. Its lints
-- read only catalogs and statistics, which any role can, except the DO block
-- splinter opens with: it reads storage.buckets for 0025, and a reader without
-- USAGE on storage fails the whole run there rather than skipping that lint.
--
-- storage.buckets carries RLS, so a column grant alone would let the reader in
-- and show it nothing; 0025 would quietly never fire. The policy shows it the
-- rows the lint asks for (public buckets) and no others.
--
-- CNPG owns the login, its password and the pg_read_all_stats membership
-- (managed.roles in kube/kilobase/manifests/postgres-cluster.yaml). This only
-- makes sure the role exists, without LOGIN, so the grants below have a
-- subject whichever runs first.

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'advisor_reader') THEN
        CREATE ROLE advisor_reader NOLOGIN;
    END IF;
END $$;

-- storage.buckets is created by storage-api, not by a migration, so a replica
-- without storage-api has the schema and no table.
DO $$ BEGIN
    IF to_regnamespace('storage') IS NOT NULL THEN
        GRANT USAGE ON SCHEMA storage TO advisor_reader;
    END IF;
    IF to_regclass('storage.buckets') IS NOT NULL THEN
        GRANT SELECT (id, name, public) ON storage.buckets TO advisor_reader;
        DROP POLICY IF EXISTS advisor_reader_public_buckets ON storage.buckets;
        CREATE POLICY advisor_reader_public_buckets ON storage.buckets
            FOR SELECT TO advisor_reader USING (public);
    END IF;
END $$;

-- migrate:down

DO $$ BEGIN
    IF to_regclass('storage.buckets') IS NOT NULL THEN
        DROP POLICY IF EXISTS advisor_reader_public_buckets ON storage.buckets;
        REVOKE SELECT (id, name, public) ON storage.buckets FROM advisor_reader;
    END IF;
    IF to_regnamespace('storage') IS NOT NULL THEN
        REVOKE USAGE ON SCHEMA storage FROM advisor_reader;
    END IF;
END $$;
-- The role is left: CNPG owns it once kilobase syncs, and dropping it here
-- would fight that reconcile.

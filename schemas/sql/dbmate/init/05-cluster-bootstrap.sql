-- ============================================================
-- What the cluster has in `supabase` that no migration made.
--
-- Created by hand on the cluster, or by CNPG, so a fresh replica has none
-- of it: the migrations that guard on pg_cron skipped their schedules in
-- silence, and ones that pass only for a superuser passed nowhere but
-- production. Schemas are the cluster's; pg_cron lands in pg_catalog
-- through supautils.extensions_parameter_overrides.
-- ============================================================

-- CNPG's superuserSecret makes postgres a superuser; the supabase image
-- does not.
ALTER ROLE postgres SUPERUSER;

-- GoTrue's migrations run as supabase_auth_admin, as the cluster's auth
-- service does. A local password, like the rest of this replica's.
ALTER ROLE supabase_auth_admin WITH PASSWORD 'postgres';

CREATE EXTENSION IF NOT EXISTS pg_cron;
CREATE EXTENSION IF NOT EXISTS pg_net WITH SCHEMA extensions;
CREATE EXTENSION IF NOT EXISTS pg_graphql WITH SCHEMA graphql;
CREATE EXTENSION IF NOT EXISTS pgsodium;
CREATE EXTENSION IF NOT EXISTS wrappers WITH SCHEMA extensions;
CREATE EXTENSION IF NOT EXISTS kilobase CASCADE;

-- dbmate's own table, as its first run on the cluster made it.
CREATE SCHEMA IF NOT EXISTS dbmate;
CREATE TABLE IF NOT EXISTS dbmate.schema_migrations (
    version character varying(128) NOT NULL PRIMARY KEY
);

-- The supabase image gives postgres default grants in public and storage; the
-- cluster has none for postgres there, and holds the storage ones as
-- supabase_admin. postgres is left on the built-in defaults; 20261126234129
-- then takes PUBLIC EXECUTE off what it creates.
ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA public
    REVOKE ALL ON TABLES FROM PUBLIC, anon, authenticated, postgres, service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA public
    REVOKE ALL ON SEQUENCES FROM PUBLIC, anon, authenticated, postgres, service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA public
    REVOKE ALL ON FUNCTIONS FROM PUBLIC, anon, authenticated, postgres, service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA storage
    REVOKE ALL ON TABLES FROM PUBLIC, anon, authenticated, postgres, service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA storage
    REVOKE ALL ON SEQUENCES FROM PUBLIC, anon, authenticated, postgres, service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA storage
    REVOKE ALL ON FUNCTIONS FROM PUBLIC, anon, authenticated, postgres, service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA storage
    GRANT ALL ON TABLES TO postgres, service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA storage
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO anon, authenticated;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA storage
    GRANT ALL ON SEQUENCES TO postgres, anon, authenticated, service_role;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA storage
    GRANT EXECUTE ON FUNCTIONS TO postgres, anon, authenticated, service_role;

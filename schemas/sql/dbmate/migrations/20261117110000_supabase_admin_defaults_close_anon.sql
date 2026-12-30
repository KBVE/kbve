-- migrate:up

-- ============================================================
-- What supabase_admin creates in public no longer opens itself to anon.
--
-- Supabase ships default privileges for supabase_admin in public that grant
-- anon everything on new tables and sequences and EXECUTE on new functions.
-- 20261113020000 closed the objects that had already taken them (the
-- kilobase extension's, public.user_search); this closes the default, so
-- the next extension member or Studio-made table does not reopen it.
-- authenticated keeps its defaults: RLS is its lock, and the app relies on
-- them. An object meant for anon is granted to it by name.
-- ============================================================

ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA public
    REVOKE ALL ON TABLES FROM anon;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA public
    REVOKE ALL ON SEQUENCES FROM anon;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA public
    REVOKE ALL ON FUNCTIONS FROM anon;

-- migrate:down

ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA public
    GRANT ALL ON TABLES TO anon;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA public
    GRANT ALL ON SEQUENCES TO anon;
ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA public
    GRANT ALL ON FUNCTIONS TO anon;

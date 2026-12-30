-- Supabase Realtime is retired (#173); its table and helpers are gone.
-- No table uses this trigger function; the down section of the removal does.

BEGIN;

CREATE OR REPLACE FUNCTION public.update_updated_at_column()
RETURNS TRIGGER AS $$
BEGIN
    NEW.updated_at = NOW();
    RETURN NEW;
END;
$$ language 'plpgsql' SET search_path = '';

ALTER FUNCTION public.update_updated_at_column() OWNER TO supabase_admin;
REVOKE ALL ON FUNCTION public.update_updated_at_column() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.update_updated_at_column() TO service_role;
GRANT EXECUTE ON FUNCTION public.update_updated_at_column() TO postgres;

COMMIT;

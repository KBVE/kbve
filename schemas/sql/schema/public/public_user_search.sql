-- CNPG Pooler auth query: PgBouncer resolves pooled logins through this.

BEGIN;

CREATE OR REPLACE FUNCTION public.user_search(uname text)
 RETURNS TABLE(usename name, passwd text)
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
        SELECT usename, passwd
          FROM pg_catalog.pg_shadow
         WHERE usename = $1;
    $function$;

ALTER FUNCTION public.user_search(uname text) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.user_search(uname text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.user_search(uname text) TO cnpg_pooler_pgbouncer;
COMMENT ON FUNCTION public.user_search(uname text) IS
    'CNPG Pooler auth-query target. Used by PgBouncer as auth_user cnpg_pooler_pgbouncer to look up SCRAM credentials for the user a client is attempting to log in as. Mirrors CNPG''s stock function.';

COMMIT;

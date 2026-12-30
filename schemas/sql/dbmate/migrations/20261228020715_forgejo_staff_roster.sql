-- migrate:up

-- Who holds a staff permission, for kube/forgejo's staff-sync job. The forgejo
-- role reads neither staff nor profile, so it gets this and not the bitmask.
CREATE OR REPLACE FUNCTION public.forgejo_staff_roster()
RETURNS TABLE (user_id uuid, username text)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT m.user_id, u.username
      FROM staff.members AS m
      JOIN profile.username AS u ON u.user_id = m.user_id
     WHERE m.permissions <> 0
     ORDER BY u.username;
$$;

ALTER FUNCTION public.forgejo_staff_roster() OWNER TO postgres;

REVOKE ALL ON FUNCTION public.forgejo_staff_roster() FROM PUBLIC, anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.forgejo_staff_roster() TO forgejo;

-- migrate:down

DROP FUNCTION IF EXISTS public.forgejo_staff_roster();

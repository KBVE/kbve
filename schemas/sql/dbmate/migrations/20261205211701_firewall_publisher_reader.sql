-- migrate:up

-- services/firewall reads the rules it publishes with its own login, not
-- service_role. It reads the rule tables and the version, never the audit log,
-- and writes nothing.
--
-- CNPG owns the login and its password (managed.roles in
-- kube/kilobase/manifests/postgres-cluster.yaml); this only makes sure the
-- role exists, so the grants have a subject whichever runs first.

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'firewall_publisher') THEN
        CREATE ROLE firewall_publisher NOLOGIN;
    END IF;
END $$;

GRANT USAGE ON SCHEMA firewall TO firewall_publisher;

DO $$
DECLARE
    t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['bans', 'words', 'limits', 'limit_steps', 'state'] LOOP
        EXECUTE format('CREATE POLICY firewall_publisher_read ON firewall.%I FOR SELECT TO firewall_publisher USING (true)', t);
    END LOOP;
    FOREACH t IN ARRAY ARRAY['words', 'limits', 'limit_steps', 'state'] LOOP
        EXECUTE format('GRANT SELECT ON firewall.%I TO firewall_publisher', t);
    END LOOP;
END $$;
-- What a ban says to a reader, not why staff made it or who.
GRANT SELECT (id, subject_kind, subject, surface, effect, public_reason, expires_at, revoked_at)
    ON firewall.bans TO firewall_publisher;

DO $$
BEGIN
    IF has_table_privilege('firewall_publisher', 'firewall.actions', 'SELECT')
       OR has_column_privilege('firewall_publisher', 'firewall.bans', 'reason', 'SELECT')
       OR has_column_privilege('firewall_publisher', 'firewall.bans', 'created_by', 'SELECT')
       OR has_table_privilege('firewall_publisher', 'firewall.words', 'INSERT')
       OR has_table_privilege('firewall_publisher', 'firewall.state', 'UPDATE')
       OR has_function_privilege('firewall_publisher', 'firewall.service_ban(text, text, text, text, text, text, text, integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'firewall_publisher can do more than read the rules';
    END IF;
END $$;

-- migrate:down

DO $$
DECLARE
    t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['bans', 'words', 'limits', 'limit_steps', 'state'] LOOP
        EXECUTE format('DROP POLICY IF EXISTS firewall_publisher_read ON firewall.%I', t);
        EXECUTE format('REVOKE ALL ON firewall.%I FROM firewall_publisher', t);
    END LOOP;
END $$;
REVOKE SELECT (id, subject_kind, subject, surface, effect, public_reason, expires_at, revoked_at)
    ON firewall.bans FROM firewall_publisher;
REVOKE ALL ON SCHEMA firewall FROM firewall_publisher;

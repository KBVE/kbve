-- OWS Schema: schema, the ows role and schema-level access. The table files
-- set search_path to ows and fail until this has run.

CREATE SCHEMA IF NOT EXISTS ows;

CREATE EXTENSION IF NOT EXISTS pgcrypto SCHEMA public;

-- LOGIN disabled: the game servers reach it through a connection string.
DO $$ BEGIN
    IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'ows') THEN
        CREATE ROLE ows NOLOGIN;
    END IF;
END $$;

REVOKE ALL ON SCHEMA ows FROM anon, authenticated, PUBLIC;
GRANT USAGE ON SCHEMA ows TO service_role;
GRANT USAGE ON SCHEMA ows TO ows;

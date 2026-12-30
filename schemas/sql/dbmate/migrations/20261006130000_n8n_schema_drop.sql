-- migrate:up

-- Windmill replaced n8n and the deployment is gone; prod no longer has an n8n
-- schema at all, so this only brings replicas built from the migrations in line
-- with it. No CASCADE: anything that ever landed in n8n stops this instead of
-- going with it.

DROP SCHEMA IF EXISTS n8n;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'n8n') THEN
        RAISE EXCEPTION 'schema n8n must be gone';
    END IF;
END;
$$;

-- migrate:down

-- Replays 20260302100000: the empty container n8n's TypeORM filled on boot.

CREATE SCHEMA IF NOT EXISTS n8n;

COMMENT ON SCHEMA n8n IS
    'n8n workflow engine schema. Tables managed by n8n TypeORM, not dbmate.';

GRANT ALL ON SCHEMA n8n TO postgres;
GRANT USAGE ON SCHEMA n8n TO service_role;

ALTER DEFAULT PRIVILEGES IN SCHEMA n8n
    GRANT SELECT ON TABLES TO service_role;

ALTER DEFAULT PRIVILEGES IN SCHEMA n8n
    GRANT USAGE ON SEQUENCES TO service_role;

REVOKE ALL ON SCHEMA n8n FROM PUBLIC;
REVOKE ALL ON SCHEMA n8n FROM anon;
REVOKE ALL ON SCHEMA n8n FROM authenticated;

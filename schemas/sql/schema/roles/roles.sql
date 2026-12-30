-- Cluster roles the migrations create, beyond the Supabase roles that
-- dbmate/init/00-roles.sql provides. Mirror of migrations 20260323210000,
-- 20260330210000, 20260515064554, 20260707000000, 20260709180000,
-- 20260807120000, 20261002120000, 20261127113349,
-- 20261205211701, 20261214041428, 20261221231046. Review surface only.
--
-- No passwords: forgejo and stalwart get theirs out of band in production, and
-- a credential in a review surface is one that gets copied.

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ows') THEN
        CREATE ROLE ows NOLOGIN;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'forgejo') THEN
        CREATE ROLE forgejo LOGIN;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'cnpg_pooler_pgbouncer') THEN
        CREATE ROLE cnpg_pooler_pgbouncer LOGIN;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'windmill_user') THEN
        CREATE ROLE windmill_user NOLOGIN;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'windmill_admin') THEN
        CREATE ROLE windmill_admin NOLOGIN BYPASSRLS;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'store_api_owner') THEN
        CREATE ROLE store_api_owner NOLOGIN NOINHERIT;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'stalwart') THEN
        CREATE ROLE stalwart LOGIN CONNECTION LIMIT 20;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'mail_discord') THEN
        CREATE ROLE mail_discord NOLOGIN;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'firewall_publisher') THEN
        CREATE ROLE firewall_publisher NOLOGIN;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'machine_reader') THEN
        CREATE ROLE machine_reader NOLOGIN;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'windmill') THEN
        CREATE ROLE windmill LOGIN;
    END IF;
END $$;

GRANT windmill_user TO windmill_admin;

-- Owner of the windmill schema, whose tables Windmill's own migrations make.
GRANT windmill_user, windmill_admin TO windmill;
ALTER DEFAULT PRIVILEGES FOR ROLE windmill REVOKE EXECUTE ON FUNCTIONS FROM PUBLIC;

-- Stalwart issues unqualified DDL; the pin keeps it inside its own schema.
ALTER ROLE stalwart SET search_path TO stalwart;

DO $$ BEGIN
    EXECUTE format('GRANT CONNECT ON DATABASE %I TO cnpg_pooler_pgbouncer', current_database());
END $$;

COMMENT ON ROLE forgejo IS
    'Dedicated Forgejo role — full DDL/DML within forgejo schema only.';

COMMENT ON ROLE cnpg_pooler_pgbouncer IS
    'PgBouncer auth_user. CNPG signs an mTLS client cert with CN matching '
    'this role; the pooler then runs public.user_search to authenticate '
    'every downstream client. Required by every Pooler in this cluster.';

COMMENT ON ROLE stalwart IS
    'Dedicated Stalwart Mail Server role — full DDL/DML within stalwart schema only.';

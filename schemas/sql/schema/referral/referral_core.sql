-- ============================================================
-- REFERRAL SCHEMA — Per-user referral links, click log, reward policy
--
-- Surface
--   /referral/@<handle>/             → user's default target
--   /referral/@<handle>/<target>/    → specific target from the catalog
--
-- Source of truth (proto):
--   packages/data/proto/referral/referral.proto
--
-- Applied migrations:
--   - 20260515220000_wallet_source_kind_referral.sql
--       Adds 'referral' to wallet.source_kind. Lives in its own
--       migration because ALTER TYPE ... ADD VALUE is allowed inside a
--       transaction in Postgres 12+ but the new value cannot be used in
--       the same transaction it was added in.
--   - 20260515221756_referral_schema_init.sql
--       Schema, tables, RPCs.
--   - 20261113040000_referral_credit_capped.sql
--       Dedup by subnet across targets; daily credit cap per referrer.
--
-- Privacy: raw IPs are never persisted. The Phase 2 axum handler hashes
-- the visitor IP via HMAC-SHA256(REFERRAL_HASH_SECRET, ip) and the
-- /24 IPv4 (or /48 IPv6) subnet prefix before calling record_click.
--
-- Depends on:
--   - auth.users (Supabase)
--   - wallet.account, wallet.balance, wallet.ledger
--   - wallet.service_credit() — reward path
--   - wallet.source_kind enum carries 'referral'
--   - pgcrypto / gen_random_uuid()
-- ============================================================

CREATE EXTENSION IF NOT EXISTS pgcrypto;

CREATE SCHEMA IF NOT EXISTS referral;

-- Service-only for Phase 1. authenticated users hit the axum handler
-- (service_role); they never touch this schema directly.
GRANT USAGE ON SCHEMA referral TO service_role;

-- ============================================================
-- TABLES
-- ============================================================

-- Catalog of redirect destinations. Admin-curated.
CREATE TABLE IF NOT EXISTS referral.target (
    slug         TEXT PRIMARY KEY
                   CHECK (slug ~ '^[a-z0-9][a-z0-9-]{0,62}$'),
    title        TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 120),
    -- Coarse safety net: require http(s)://, forbid whitespace / control
    -- chars. Application code does proper URL validation.
    url          TEXT NOT NULL
                   CHECK (url ~ '^https?://[^[:space:][:cntrl:]]+$'),
    description  TEXT,
    active       BOOLEAN NOT NULL DEFAULT TRUE,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Catalog rows ARE re-applied on re-run (DO UPDATE) so URL fixes and
-- title bumps land without a separate migration.
INSERT INTO referral.target (slug, title, url, description) VALUES
    ('rareicon',
     'RareIcon on Steam',
     'https://store.steampowered.com/app/2238370/RareIcon/',
     'Bullet-hell roguelite — Chip vs DaemonCorps.'),
    ('mc',
     'KBVE Minecraft',
     'https://kbve.com/mc/',
     'KBVE Minecraft server hub.')
ON CONFLICT (slug) DO UPDATE
    SET title       = EXCLUDED.title,
        url         = EXCLUDED.url,
        description = EXCLUDED.description;

-- Which targets each user can refer to + the primary target for short
-- URLs. active = FALSE disables a row without losing history.
CREATE TABLE IF NOT EXISTS referral.user_target (
    user_id      UUID NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    target_slug  TEXT NOT NULL REFERENCES referral.target(slug) ON DELETE CASCADE,
    is_default   BOOLEAN NOT NULL DEFAULT FALSE,
    active       BOOLEAN NOT NULL DEFAULT TRUE,
    enabled_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    disabled_at  TIMESTAMPTZ,
    PRIMARY KEY (user_id, target_slug),
    CONSTRAINT user_target_active_disabled_chk
        CHECK (
            (active AND disabled_at IS NULL)
         OR (NOT active AND disabled_at IS NOT NULL)
        )
);
-- One active default per user.
CREATE UNIQUE INDEX IF NOT EXISTS user_target_one_default
    ON referral.user_target (user_id)
    WHERE is_default AND active;
CREATE INDEX IF NOT EXISTS user_target_target_slug_fkey_idx
    ON referral.user_target (target_slug);

-- Append-only click log. One row per HTTP hit.
CREATE TABLE IF NOT EXISTS referral.click (
    id            BIGSERIAL PRIMARY KEY,
    referrer_id   UUID NOT NULL REFERENCES auth.users(id),
    target_slug   TEXT NOT NULL REFERENCES referral.target(slug),
    ip_hash       BYTEA NOT NULL,
    subnet_hash   BYTEA NOT NULL,
    user_agent    TEXT,
    referer       TEXT,
    accept_lang   TEXT,
    qualified     BOOLEAN NOT NULL DEFAULT FALSE,
    credited      BOOLEAN NOT NULL DEFAULT FALSE,
    -- ON DELETE RESTRICT because credited = TRUE implies a real ledger
    -- row; SET NULL would let a stray ledger DELETE silently drift the
    -- invariant. wallet.ledger is append-only in practice.
    ledger_id     BIGINT REFERENCES wallet.ledger(id) ON DELETE RESTRICT,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT click_credit_ledger_chk
        CHECK (
            (credited AND ledger_id IS NOT NULL)
         OR (NOT credited AND ledger_id IS NULL)
        )
);
CREATE INDEX IF NOT EXISTS click_created_at ON referral.click (created_at);
CREATE INDEX IF NOT EXISTS click_target_slug_fkey_idx ON referral.click (target_slug);
CREATE INDEX IF NOT EXISTS click_subnet_dedup_idx
    ON referral.click (referrer_id, subnet_hash, created_at DESC)
    WHERE qualified;
CREATE INDEX IF NOT EXISTS click_referrer_credited_at_idx
    ON referral.click (referrer_id, created_at DESC)
    WHERE credited;
-- One click maps to at most one ledger row.
CREATE UNIQUE INDEX IF NOT EXISTS click_ledger_id_uq
    ON referral.click (ledger_id)
    WHERE ledger_id IS NOT NULL;

COMMENT ON COLUMN referral.click.ip_hash IS
    'HMAC-SHA256(server_secret, ip) — never store raw IP.';
COMMENT ON COLUMN referral.click.subnet_hash IS
    'HMAC-SHA256(server_secret, /24 IPv4 or /48 IPv6 prefix).';
COMMENT ON COLUMN referral.click.qualified IS
    'TRUE iff this click was the first inside the policy dedup window for
     the (referrer, subnet_hash) pair, across all targets.';
COMMENT ON COLUMN referral.click.credited IS
    'TRUE iff wallet.service_credit actually ran for this click (qualified,
     credits_per_click > 0, and the referrer under its daily cap).
     ledger_id is populated iff credited.';
COMMENT ON COLUMN referral.click.ledger_id IS
    'wallet.ledger.id of the credit. NULL when credited = FALSE.';

-- Single-row reward economics. Updating the row retunes live.
CREATE TABLE IF NOT EXISTS referral.reward_policy (
    id                  SMALLINT PRIMARY KEY CHECK (id = 1),
    credits_per_click   BIGINT NOT NULL DEFAULT 10
                        CHECK (credits_per_click >= 0),
    dedup_window_days   INTEGER NOT NULL DEFAULT 30
                        CHECK (dedup_window_days BETWEEN 1 AND 365),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Subnet dedup still pays for every /24 or /48 a farmer can rent;
    -- this bounds what that buys. Above what a link shared to friends
    -- earns in a day.
    max_credited_per_referrer_per_day INTEGER NOT NULL DEFAULT 20
                        CHECK (max_credited_per_referrer_per_day >= 0)
);
INSERT INTO referral.reward_policy (id, credits_per_click, dedup_window_days)
VALUES (1, 10, 30)
ON CONFLICT (id) DO NOTHING;

-- Auto-bump updated_at on policy changes so audits don't have to trust
-- that the admin remembered to set it manually.
CREATE OR REPLACE FUNCTION referral.reward_policy_touch()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $fn$
BEGIN
    -- statement_timestamp() matches the RPC-side audit semantics
    -- (record_click also captures statement_timestamp into v_now).
    NEW.updated_at := statement_timestamp();
    RETURN NEW;
END;
$fn$;
DROP TRIGGER IF EXISTS reward_policy_set_updated_at ON referral.reward_policy;
CREATE TRIGGER reward_policy_set_updated_at
    BEFORE UPDATE ON referral.reward_policy
    FOR EACH ROW EXECUTE FUNCTION referral.reward_policy_touch();

COMMENT ON TABLE referral.target IS
    'Curated redirect destinations. Admin-only writes (no RLS policy grants).';

-- ============================================================
-- ROW LEVEL SECURITY
--
-- Direct table access from PostgREST is denied. All reads / writes
-- go through SECURITY DEFINER functions in referral_rpcs.sql.
-- ============================================================
ALTER TABLE referral.target          ENABLE ROW LEVEL SECURITY;
ALTER TABLE referral.user_target     ENABLE ROW LEVEL SECURITY;
ALTER TABLE referral.click           ENABLE ROW LEVEL SECURITY;
ALTER TABLE referral.reward_policy   ENABLE ROW LEVEL SECURITY;

-- Revoke from service_role too so direct PostgREST table access stays
-- closed. SECURITY DEFINER functions are owned by postgres and ignore
-- service_role's table grants entirely.
REVOKE ALL ON ALL TABLES    IN SCHEMA referral FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA referral FROM PUBLIC, anon, authenticated, service_role;

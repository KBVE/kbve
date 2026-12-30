-- migrate:up

-- ============================================================
-- A referral pays for a visitor, not for a request.
--
-- record_click credited once per (referrer, target, ip_hash) inside the
-- dedup window and nothing else, from an unauthenticated GET. Every fresh
-- address paid, and every enabled target multiplied it: one IPv6 /64 is
-- enough addresses to mint without limit. subnet_hash was written but
-- never read.
--
-- - Dedup is now (referrer, subnet_hash) across every target. One network
--   counts as one visitor for a referrer, whichever target link it used.
-- - A referrer is credited at most max_credited_per_referrer_per_day
--   times in any rolling 24 hours. Subnet dedup alone still pays for each
--   /24 or /48 a farmer can rent; the cap bounds what that buys. Twenty
--   is above what a real link shared to friends earns in a day.
-- - The advisory lock is per referrer, so the cap count and the dedup
--   read cannot race a concurrent click for the same referrer.
--
-- Clicks past the cap still log as qualified so the stats see them.
-- ============================================================

ALTER TABLE referral.reward_policy
    ADD COLUMN IF NOT EXISTS max_credited_per_referrer_per_day INTEGER
        NOT NULL DEFAULT 20
        CHECK (max_credited_per_referrer_per_day >= 0);

DROP INDEX IF EXISTS referral.click_dedup_idx;
CREATE INDEX IF NOT EXISTS click_subnet_dedup_idx
    ON referral.click (referrer_id, subnet_hash, created_at DESC)
    WHERE qualified;
CREATE INDEX IF NOT EXISTS click_referrer_credited_at_idx
    ON referral.click (referrer_id, created_at DESC)
    WHERE credited;

COMMENT ON COLUMN referral.click.qualified IS
    'TRUE iff this click was the first inside the policy dedup window for
     the (referrer, subnet_hash) pair, across all targets.';
COMMENT ON COLUMN referral.click.credited IS
    'TRUE iff wallet.service_credit actually ran for this click (qualified,
     credits_per_click > 0, and the referrer under its daily cap).
     ledger_id is populated iff credited.';

CREATE OR REPLACE FUNCTION referral.record_click(
    p_referrer_id  UUID,
    p_target_slug  TEXT,
    p_ip_hash      BYTEA,
    p_subnet_hash  BYTEA,
    p_user_agent   TEXT DEFAULT NULL,
    p_referer      TEXT DEFAULT NULL,
    p_accept_lang  TEXT DEFAULT NULL
)
RETURNS TABLE (
    click_id     BIGINT,
    target_slug  TEXT,
    target_url   TEXT,
    qualified    BOOLEAN,
    credited     BOOLEAN,
    ledger_id    BIGINT
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $fn$
DECLARE
    v_now           TIMESTAMPTZ := statement_timestamp();
    v_policy        referral.reward_policy%ROWTYPE;
    v_target        referral.target%ROWTYPE;
    v_qualifies     BOOLEAN := FALSE;
    v_credited_day  INTEGER;
    v_account_id    UUID;
    v_ledger_id     BIGINT;
    v_click_id      BIGINT;
    v_idem_key      UUID;
    v_credited      BOOLEAN := FALSE;
BEGIN
    IF p_referrer_id IS NULL THEN
        RAISE EXCEPTION 'referrer_id is required' USING ERRCODE = '22023';
    END IF;
    IF p_target_slug IS NULL THEN
        RAISE EXCEPTION 'target_slug is required' USING ERRCODE = '22023';
    END IF;
    p_target_slug := lower(btrim(p_target_slug));
    IF p_target_slug = '' THEN
        RAISE EXCEPTION 'target_slug is required' USING ERRCODE = '22023';
    END IF;
    IF p_ip_hash IS NULL OR octet_length(p_ip_hash) <> 32 THEN
        RAISE EXCEPTION 'ip_hash must be a 32-byte HMAC-SHA256 digest'
            USING ERRCODE = '22023';
    END IF;
    IF p_subnet_hash IS NULL OR octet_length(p_subnet_hash) <> 32 THEN
        RAISE EXCEPTION 'subnet_hash must be a 32-byte HMAC-SHA256 digest'
            USING ERRCODE = '22023';
    END IF;

    PERFORM pg_advisory_xact_lock(
        hashtextextended('referral.click:' || p_referrer_id::TEXT, 0)
    );

    SELECT * INTO v_policy FROM referral.reward_policy WHERE id = 1;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'reward policy missing' USING ERRCODE = 'RFP01';
    END IF;

    SELECT * INTO v_target
      FROM referral.target
     WHERE slug = p_target_slug AND active;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'target % not found or inactive', p_target_slug
            USING ERRCODE = 'RFT01';
    END IF;

    IF NOT EXISTS (
        SELECT 1
          FROM referral.user_target ut
         WHERE ut.user_id      = p_referrer_id
           AND ut.target_slug  = p_target_slug
           AND ut.active
    ) THEN
        RAISE EXCEPTION 'referrer % has target % disabled or unset',
                        p_referrer_id, p_target_slug
            USING ERRCODE = 'RFU01';
    END IF;

    v_qualifies := NOT EXISTS (
        SELECT 1
          FROM referral.click c
         WHERE c.referrer_id = p_referrer_id
           AND c.subnet_hash = p_subnet_hash
           AND c.qualified
           AND c.created_at  >= v_now - make_interval(days => v_policy.dedup_window_days)
    );

    -- The ledger entry carries ref_id = click_id, and a failed credit
    -- rolls the click back with it, so the row goes in first.
    INSERT INTO referral.click (
        referrer_id, target_slug, ip_hash, subnet_hash,
        user_agent, referer, accept_lang,
        qualified, credited, ledger_id
    ) VALUES (
        p_referrer_id, p_target_slug, p_ip_hash, p_subnet_hash,
        NULLIF(left(p_user_agent, 256), ''),
        NULLIF(left(p_referer, 512), ''),
        NULLIF(left(p_accept_lang, 64), ''),
        v_qualifies, FALSE, NULL
    )
    RETURNING id INTO v_click_id;

    IF v_qualifies AND v_policy.credits_per_click > 0 THEN
        SELECT count(*) INTO v_credited_day
          FROM referral.click c
         WHERE c.referrer_id = p_referrer_id
           AND c.credited
           AND c.created_at  >= v_now - INTERVAL '1 day';

        IF v_credited_day < v_policy.max_credited_per_referrer_per_day THEN
            v_account_id := referral.ensure_referrer_account(p_referrer_id);

            v_idem_key := (md5('referral.click:' || v_click_id::TEXT))::UUID;

            v_ledger_id := wallet.service_credit(
                v_account_id,
                'credits'::wallet.currency_kind,
                v_policy.credits_per_click,
                'referral'::wallet.source_kind,
                'referral_click',
                'referral_click',
                v_click_id,
                v_idem_key
            );

            UPDATE referral.click
               SET credited  = TRUE,
                   ledger_id = v_ledger_id
             WHERE id = v_click_id;

            v_credited := TRUE;
        END IF;
    END IF;

    RETURN QUERY
    SELECT v_click_id,
           v_target.slug,
           v_target.url,
           v_qualifies,
           v_credited,
           v_ledger_id;
END;
$fn$;

ALTER FUNCTION referral.record_click(
    UUID, TEXT, BYTEA, BYTEA, TEXT, TEXT, TEXT
) OWNER TO postgres;
REVOKE ALL ON FUNCTION referral.record_click(
    UUID, TEXT, BYTEA, BYTEA, TEXT, TEXT, TEXT
) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION referral.record_click(
    UUID, TEXT, BYTEA, BYTEA, TEXT, TEXT, TEXT
) TO service_role;

-- migrate:down

-- Clicks logged under the new rules stay; only the rules go back.

CREATE OR REPLACE FUNCTION referral.record_click(
    p_referrer_id  UUID,
    p_target_slug  TEXT,
    p_ip_hash      BYTEA,
    p_subnet_hash  BYTEA,
    p_user_agent   TEXT DEFAULT NULL,
    p_referer      TEXT DEFAULT NULL,
    p_accept_lang  TEXT DEFAULT NULL
)
RETURNS TABLE (
    click_id     BIGINT,
    target_slug  TEXT,
    target_url   TEXT,
    qualified    BOOLEAN,
    credited     BOOLEAN,
    ledger_id    BIGINT
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $fn$
DECLARE
    v_now          TIMESTAMPTZ := statement_timestamp();
    v_policy       referral.reward_policy%ROWTYPE;
    v_target       referral.target%ROWTYPE;
    v_existing_id  BIGINT;
    v_qualifies    BOOLEAN := FALSE;
    v_account_id   UUID;
    v_ledger_id    BIGINT;
    v_click_id     BIGINT;
    v_idem_key     UUID;
    v_credited     BOOLEAN := FALSE;
BEGIN
    IF p_referrer_id IS NULL THEN
        RAISE EXCEPTION 'referrer_id is required' USING ERRCODE = '22023';
    END IF;
    IF p_target_slug IS NULL THEN
        RAISE EXCEPTION 'target_slug is required' USING ERRCODE = '22023';
    END IF;
    -- Normalize slug before it influences the advisory lock key or the
    -- catalog lookup. Slug-shape constraint on referral.target accepts
    -- only lowercase + dashes; reject obviously bad input here too.
    p_target_slug := lower(btrim(p_target_slug));
    IF p_target_slug = '' THEN
        RAISE EXCEPTION 'target_slug is required' USING ERRCODE = '22023';
    END IF;

    -- HMAC-SHA256 digests are exactly 32 bytes. Reject anything else so
    -- malformed (or empty) hashes cannot poison the dedup table.
    IF p_ip_hash IS NULL OR octet_length(p_ip_hash) <> 32 THEN
        RAISE EXCEPTION 'ip_hash must be a 32-byte HMAC-SHA256 digest'
            USING ERRCODE = '22023';
    END IF;
    IF p_subnet_hash IS NULL OR octet_length(p_subnet_hash) <> 32 THEN
        RAISE EXCEPTION 'subnet_hash must be a 32-byte HMAC-SHA256 digest'
            USING ERRCODE = '22023';
    END IF;

    -- Serialize concurrent clicks for the same dedup tuple so the
    -- read-before-write dedup check is race-free.
    PERFORM pg_advisory_xact_lock(
        hashtextextended(
            'referral.click:'
            || p_referrer_id::TEXT
            || ':' || p_target_slug
            || ':' || encode(p_ip_hash, 'hex'),
            0
        )
    );

    SELECT * INTO v_policy FROM referral.reward_policy WHERE id = 1;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'reward policy missing' USING ERRCODE = 'RFP01';
    END IF;

    SELECT * INTO v_target
      FROM referral.target
     WHERE slug = p_target_slug AND active;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'target % not found or inactive', p_target_slug
            USING ERRCODE = 'RFT01';
    END IF;

    -- Referrer must have this target enabled. The handler already
    -- resolves via resolve_user_target, but defense in depth.
    IF NOT EXISTS (
        SELECT 1
          FROM referral.user_target ut
         WHERE ut.user_id      = p_referrer_id
           AND ut.target_slug  = p_target_slug
           AND ut.active
    ) THEN
        RAISE EXCEPTION 'referrer % has target % disabled or unset',
                        p_referrer_id, p_target_slug
            USING ERRCODE = 'RFU01';
    END IF;

    -- Has a qualified click for this (referrer, target, IP) landed inside
    -- the dedup window? If yes, this click logs but does not credit.
    SELECT c.id INTO v_existing_id
      FROM referral.click c
     WHERE c.referrer_id = p_referrer_id
       AND c.target_slug = p_target_slug
       AND c.ip_hash     = p_ip_hash
       AND c.qualified
       AND c.created_at  >= v_now - make_interval(days => v_policy.dedup_window_days)
     ORDER BY c.created_at DESC
     LIMIT 1;

    v_qualifies := v_existing_id IS NULL;

    -- Insert the click row first so the ledger entry can carry
    -- ref_id = click_id for cross-table traceability AND so a wallet
    -- credit failure rolls the row back with it (atomic strict mode —
    -- no orphan click rows pointing at a missing ledger entry).
    --
    -- Cross-request retry guards live higher up: the advisory lock +
    -- dedup window prevent the second logical click from re-entering
    -- this branch. The wallet idempotency key here is just a stable
    -- value per *successful* credit, not a cross-RPC replay shield.
    INSERT INTO referral.click (
        referrer_id, target_slug, ip_hash, subnet_hash,
        user_agent, referer, accept_lang,
        qualified, credited, ledger_id
    ) VALUES (
        p_referrer_id, p_target_slug, p_ip_hash, p_subnet_hash,
        NULLIF(left(p_user_agent, 256), ''),
        NULLIF(left(p_referer, 512), ''),
        NULLIF(left(p_accept_lang, 64), ''),
        v_qualifies, FALSE, NULL
    )
    RETURNING id INTO v_click_id;

    IF v_qualifies AND v_policy.credits_per_click > 0 THEN
        v_account_id := referral.ensure_referrer_account(p_referrer_id);

        -- md5 of click_id yields a stable 16-byte digest the UUID type
        -- accepts unmodified. Wallet.service_credit treats matching
        -- idempotency keys as replays and returns the prior ledger_id.
        v_idem_key := (md5('referral.click:' || v_click_id::TEXT))::UUID;

        -- wallet.service_credit invariant assumed: idempotent on
        -- p_idempotency_key — re-calling with the same UUID returns
        -- the prior ledger_id instead of inserting a second row.
        v_ledger_id := wallet.service_credit(
            v_account_id,
            'credits'::wallet.currency_kind,
            v_policy.credits_per_click,
            'referral'::wallet.source_kind,
            'referral_click',
            'referral_click',
            v_click_id,
            v_idem_key
        );

        UPDATE referral.click
           SET credited  = TRUE,
               ledger_id = v_ledger_id
         WHERE id = v_click_id;

        v_credited := TRUE;
    END IF;

    RETURN QUERY
    SELECT v_click_id,
           v_target.slug,
           v_target.url,
           v_qualifies,
           v_credited,
           v_ledger_id;
END;
$fn$;

ALTER FUNCTION referral.record_click(
    UUID, TEXT, BYTEA, BYTEA, TEXT, TEXT, TEXT
) OWNER TO postgres;

REVOKE ALL ON FUNCTION referral.record_click(
    UUID, TEXT, BYTEA, BYTEA, TEXT, TEXT, TEXT
) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION referral.record_click(
    UUID, TEXT, BYTEA, BYTEA, TEXT, TEXT, TEXT
) TO service_role;

COMMENT ON COLUMN referral.click.qualified IS
    'TRUE iff this click was the first inside the policy dedup window for
     the (referrer, target, ip_hash) tuple. credited may still be FALSE
     when credits_per_click = 0.';
COMMENT ON COLUMN referral.click.credited IS
    'TRUE iff wallet.service_credit actually ran for this click (qualified
     AND credits_per_click > 0). ledger_id is populated iff credited.';

DROP INDEX IF EXISTS referral.click_referrer_credited_at_idx;
DROP INDEX IF EXISTS referral.click_subnet_dedup_idx;
CREATE INDEX IF NOT EXISTS click_dedup_idx
    ON referral.click (referrer_id, target_slug, ip_hash, created_at DESC)
    WHERE qualified;

ALTER TABLE referral.reward_policy
    DROP COLUMN IF EXISTS max_credited_per_referrer_per_day;

-- migrate:up

-- A lot purchase and a vanity renewal carry the price the person saw. One that
-- differs, or that carries none, is refused before the wallet is touched.

DROP FUNCTION public.proxy_purchase_lot(TEXT, UUID);
DROP FUNCTION mc.proxy_purchase_lot(TEXT, UUID);
DROP FUNCTION mc.service_purchase_lot(TEXT, UUID, UUID);
DROP FUNCTION discordsh.service_vanity_renew(UUID, TEXT, INTEGER, UUID);

CREATE OR REPLACE FUNCTION mc._refuse_other_price(p_what text, p_price_credits bigint, p_price_khash bigint, p_expected_credits bigint, p_expected_khash bigint)
 RETURNS void
 LANGUAGE plpgsql
 IMMUTABLE
 SET search_path TO ''
AS $function$
BEGIN
    IF p_expected_credits IS DISTINCT FROM p_price_credits
       OR p_expected_khash IS DISTINCT FROM p_price_khash THEN
        -- "must be" makes a service that predates the DETAIL answer 400, not an outage.
        RAISE EXCEPTION '% costs % credits and % khash; the price sent must be the same',
            p_what, p_price_credits, p_price_khash
            USING ERRCODE = '22023',
                  DETAIL = jsonb_build_object(
                      'price_credits', p_price_credits,
                      'price_khash', p_price_khash)::text;
    END IF;
END;
$function$;

ALTER FUNCTION mc._refuse_other_price(p_what text, p_price_credits bigint, p_price_khash bigint, p_expected_credits bigint, p_expected_khash bigint) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc._refuse_other_price(p_what text, p_price_credits bigint, p_price_khash bigint, p_expected_credits bigint, p_expected_khash bigint) FROM PUBLIC, anon, authenticated, service_role;

CREATE OR REPLACE FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid DEFAULT gen_random_uuid(), p_expected_credits bigint DEFAULT NULL::bigint, p_expected_khash bigint DEFAULT NULL::bigint)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_existing_purchase_id TEXT;
    v_existing_lot         TEXT;
    v_existing_buyer       UUID;
    v_lot_state            SMALLINT;
    v_price_credits        BIGINT;
    v_price_khash          BIGINT;
    v_account_id           UUID;
    v_credits_ledger_id    BIGINT;
    v_khash_ledger_id      BIGINT;
    v_purchase_id          TEXT;
BEGIN
    -- service_role callers can hit this directly; mirror the cheap
    -- public-wrapper guards inline so a bad arg surfaces a clear error
    -- before the advisory lock or the lot-row FOR UPDATE.
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null' USING ERRCODE = '22004';
    END IF;
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key cannot be null' USING ERRCODE = '22004';
    END IF;

    -- Advisory lock: serialize same-key retries before the existing-row
    -- check; namespace by op so cross-op key reuse doesn't deadlock.
    PERFORM pg_advisory_xact_lock(hashtextextended('mc.purchase:' || p_idempotency_key::text, 0));

    SELECT purchase_id, lot_id, buyer_user_id
      INTO v_existing_purchase_id, v_existing_lot, v_existing_buyer
      FROM mc.lot_purchase
     WHERE idempotency_key = p_idempotency_key;
    IF FOUND THEN
        IF v_existing_lot <> p_lot_id OR v_existing_buyer <> p_user_id THEN
            RAISE EXCEPTION 'idempotency_key % already used for a different lot/buyer',
                p_idempotency_key USING ERRCODE = '22023';
        END IF;
        RETURN v_existing_purchase_id;
    END IF;

    SELECT state, price_credits, price_khash
      INTO v_lot_state, v_price_credits, v_price_khash
      FROM mc.lot
     WHERE lot_id = p_lot_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'lot % does not exist', p_lot_id USING ERRCODE = 'P0002';
    END IF;
    IF v_lot_state <> 0 THEN
        RAISE EXCEPTION 'lot % is not vacant (state=%)', p_lot_id, v_lot_state
            USING ERRCODE = '22023';
    END IF;

    PERFORM mc._refuse_other_price('lot ' || p_lot_id, v_price_credits, v_price_khash,
                                   p_expected_credits, p_expected_khash);

    v_account_id := mc._user_account_id(p_user_id);
    IF v_account_id IS NULL THEN
        RAISE EXCEPTION 'user % has no wallet account', p_user_id
            USING ERRCODE = 'P0002';
    END IF;

    IF v_price_credits > 0 THEN
        v_credits_ledger_id := wallet.service_debit(
            v_account_id,
            'credits'::wallet.currency_kind,
            v_price_credits,
            'purchase'::wallet.source_kind,
            'mc.lot.purchase:' || p_lot_id,
            'mc.lot',
            NULL,
            mc._derive_idem_key(p_idempotency_key, 'credits')
        );
    END IF;
    IF v_price_khash > 0 THEN
        v_khash_ledger_id := wallet.service_debit(
            v_account_id,
            'khash'::wallet.currency_kind,
            v_price_khash,
            'purchase'::wallet.source_kind,
            'mc.lot.purchase:' || p_lot_id,
            'mc.lot',
            NULL,
            mc._derive_idem_key(p_idempotency_key, 'khash')
        );
    END IF;

    INSERT INTO mc.lot_purchase (
        lot_id, buyer_user_id, price_credits, price_khash,
        wallet_credits_ledger_id, wallet_khash_ledger_id,
        idempotency_key
    ) VALUES (
        p_lot_id, p_user_id, v_price_credits, v_price_khash,
        v_credits_ledger_id, v_khash_ledger_id,
        p_idempotency_key
    )
    RETURNING purchase_id INTO v_purchase_id;

    DECLARE v_rowcount INTEGER;
    BEGIN
        UPDATE mc.lot
           SET state = 1,
               owner_user_id = p_user_id
         WHERE lot_id = p_lot_id
           AND state = 0;
        GET DIAGNOSTICS v_rowcount = ROW_COUNT;
        IF v_rowcount <> 1 THEN
            RAISE EXCEPTION 'lot % no longer vacant at purchase commit', p_lot_id
                USING ERRCODE = '22023';
        END IF;
    END;

    RETURN v_purchase_id;
END;
$function$;

ALTER FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) TO service_role;

CREATE OR REPLACE FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid DEFAULT gen_random_uuid(), p_expected_credits bigint DEFAULT NULL::bigint, p_expected_khash bigint DEFAULT NULL::bigint)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID := auth.uid();
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'not authenticated' USING ERRCODE = '42501';
    END IF;
    RETURN mc.service_purchase_lot(p_lot_id, v_uid, p_idempotency_key, p_expected_credits, p_expected_khash);
END;
$function$;

ALTER FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) TO service_role;

CREATE OR REPLACE FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid DEFAULT gen_random_uuid(), p_expected_credits bigint DEFAULT NULL::bigint, p_expected_khash bigint DEFAULT NULL::bigint)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
BEGIN
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    RETURN mc.proxy_purchase_lot(p_lot_id, p_idempotency_key, p_expected_credits, p_expected_khash);
END;
$function$;

ALTER FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) FROM PUBLIC, anon, authenticated;
COMMENT ON FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid, p_expected_credits bigint, p_expected_khash bigint) IS
    'Authenticated client RPC: charge wallet + flip the vacant lot to owned. The price has to be the one passed as expected, or nothing is charged. Pass a stable p_idempotency_key on retries so network repeats collapse to the original purchase.';
GRANT EXECUTE ON FUNCTION public.proxy_purchase_lot(TEXT, UUID, BIGINT, BIGINT) TO service_role;

CREATE FUNCTION discordsh.service_vanity_renew(
    p_user_id           UUID,
    p_name              TEXT,
    p_months            INTEGER DEFAULT 1,
    p_idempotency_key   UUID DEFAULT NULL,
    p_expected_total    BIGINT DEFAULT NULL,
    p_expected_currency TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, name TEXT, paid_until TIMESTAMPTZ, message TEXT,
              price_changed JSONB)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name  TEXT := lower(btrim(coalesce(p_name, '')));
    v_key   UUID := coalesce(p_idempotency_key, gen_random_uuid());
    v_rent  BIGINT := discordsh.vanity_rent(v_name);
    v_cost  BIGINT := v_rent * p_months;
    v_what  TEXT := format('discord.sh/%s: %s month(s)', v_name, p_months);
    v_until TIMESTAMPTZ;
    v_row   discordsh.vanities%ROWTYPE;
    h       RECORD;
BEGIN
    IF p_months IS NULL OR p_months NOT BETWEEN 1 AND 12 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'Renew for 1 to 12 months.', NULL::JSONB;
        RETURN;
    END IF;
    PERFORM discordsh.vanity_lock(v_name);
    SELECT * INTO v_row FROM discordsh.vanities v WHERE v.name = v_name;
    SELECT * INTO h FROM discordsh.vanity_holder(v_name);
    IF v_row.name IS NULL OR h.user_id IS DISTINCT FROM p_user_id THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name is not yours.', NULL::JSONB;
        RETURN;
    END IF;
    -- A retry of a renewal that went through answers as it did, unpaid twice.
    -- The key only counts for this holder's own renewal of this name; any
    -- other use of it is refused rather than answered as done.
    IF EXISTS (SELECT 1 FROM wallet.ledger l WHERE l.idempotency_key = v_key) THEN
        IF EXISTS (SELECT 1 FROM wallet.ledger l
                    WHERE l.idempotency_key = v_key
                      AND l.account_id = h.account_id
                      AND l.ref_type = 'discordsh_vanity:' || v_name
                      AND l.delta < 0
                      AND l.reason = v_what) THEN
            RETURN QUERY SELECT true, v_name, v_row.paid_until,
                format('discord.sh/%s is paid until %s.', v_name,
                       to_char(v_row.paid_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY')), NULL::JSONB;
        ELSE
            RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
                'That request was already used for something else; try again.', NULL::JSONB;
        END IF;
        RETURN;
    END IF;
    IF v_rent = 0 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('discord.sh/%s has no rent to renew: it stays yours while it points at a live listing.', v_name), NULL::JSONB;
        RETURN;
    END IF;
    IF discordsh.vanity_state(v_row.paid_until) = 'lapsed' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name has been released.', NULL::JSONB;
        RETURN;
    END IF;

    IF p_expected_total IS DISTINCT FROM v_cost OR p_expected_currency IS DISTINCT FROM 'credits' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('This is not the price you were shown, so nothing was charged: %s month(s) of discord.sh/%s costs %s credits. Reload the page to see the price now.',
                   p_months, v_name, v_cost),
            jsonb_build_object('rent', v_rent, 'total', v_cost, 'currency', 'credits');
        RETURN;
    END IF;

    BEGIN
        PERFORM wallet.service_debit(h.account_id, 'credits', v_cost, 'purchase',
            v_what,
            'discordsh_vanity:' || v_name, NULL, v_key);
    EXCEPTION WHEN SQLSTATE '53100' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('Not enough credits: %s month(s) of discord.sh/%s costs %s credits.',
                   p_months, v_name, v_cost), NULL::JSONB;
        RETURN;
    END;

    -- A lapse is not paid for: renewing after it starts from now.
    UPDATE discordsh.vanities v
       SET paid_until = GREATEST(v.paid_until, NOW()) + p_months * INTERVAL '30 days',
           updated_at = NOW()
     WHERE v.name = v_name
    RETURNING v.paid_until INTO v_until;

    RETURN QUERY SELECT true, v_name, v_until,
        format('discord.sh/%s is paid until %s.', v_name,
               to_char(v_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY')), NULL::JSONB;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_vanity_renew(UUID, TEXT, INTEGER, UUID, BIGINT, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_vanity_renew(UUID, TEXT, INTEGER, UUID, BIGINT, TEXT) TO service_role;
ALTER FUNCTION discordsh.service_vanity_renew(UUID, TEXT, INTEGER, UUID, BIGINT, TEXT) OWNER TO service_role;

-- migrate:down

DROP FUNCTION public.proxy_purchase_lot(TEXT, UUID, BIGINT, BIGINT);
DROP FUNCTION mc.proxy_purchase_lot(TEXT, UUID, BIGINT, BIGINT);
DROP FUNCTION mc.service_purchase_lot(TEXT, UUID, UUID, BIGINT, BIGINT);
DROP FUNCTION mc._refuse_other_price(TEXT, BIGINT, BIGINT, BIGINT, BIGINT);
DROP FUNCTION discordsh.service_vanity_renew(UUID, TEXT, INTEGER, UUID, BIGINT, TEXT);

CREATE OR REPLACE FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid DEFAULT gen_random_uuid())
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_existing_purchase_id TEXT;
    v_existing_lot         TEXT;
    v_existing_buyer       UUID;
    v_lot_state            SMALLINT;
    v_price_credits        BIGINT;
    v_price_khash          BIGINT;
    v_account_id           UUID;
    v_credits_ledger_id    BIGINT;
    v_khash_ledger_id      BIGINT;
    v_purchase_id          TEXT;
BEGIN
    -- service_role callers can hit this directly; mirror the cheap
    -- public-wrapper guards inline so a bad arg surfaces a clear error
    -- before the advisory lock or the lot-row FOR UPDATE.
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null' USING ERRCODE = '22004';
    END IF;
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key cannot be null' USING ERRCODE = '22004';
    END IF;

    -- Advisory lock: serialize same-key retries before the existing-row
    -- check; namespace by op so cross-op key reuse doesn't deadlock.
    PERFORM pg_advisory_xact_lock(hashtextextended('mc.purchase:' || p_idempotency_key::text, 0));

    SELECT purchase_id, lot_id, buyer_user_id
      INTO v_existing_purchase_id, v_existing_lot, v_existing_buyer
      FROM mc.lot_purchase
     WHERE idempotency_key = p_idempotency_key;
    IF FOUND THEN
        IF v_existing_lot <> p_lot_id OR v_existing_buyer <> p_user_id THEN
            RAISE EXCEPTION 'idempotency_key % already used for a different lot/buyer',
                p_idempotency_key USING ERRCODE = '22023';
        END IF;
        RETURN v_existing_purchase_id;
    END IF;

    SELECT state, price_credits, price_khash
      INTO v_lot_state, v_price_credits, v_price_khash
      FROM mc.lot
     WHERE lot_id = p_lot_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'lot % does not exist', p_lot_id USING ERRCODE = 'P0002';
    END IF;
    IF v_lot_state <> 0 THEN
        RAISE EXCEPTION 'lot % is not vacant (state=%)', p_lot_id, v_lot_state
            USING ERRCODE = '22023';
    END IF;

    v_account_id := mc._user_account_id(p_user_id);
    IF v_account_id IS NULL THEN
        RAISE EXCEPTION 'user % has no wallet account', p_user_id
            USING ERRCODE = 'P0002';
    END IF;

    IF v_price_credits > 0 THEN
        v_credits_ledger_id := wallet.service_debit(
            v_account_id,
            'credits'::wallet.currency_kind,
            v_price_credits,
            'purchase'::wallet.source_kind,
            'mc.lot.purchase:' || p_lot_id,
            'mc.lot',
            NULL,
            mc._derive_idem_key(p_idempotency_key, 'credits')
        );
    END IF;
    IF v_price_khash > 0 THEN
        v_khash_ledger_id := wallet.service_debit(
            v_account_id,
            'khash'::wallet.currency_kind,
            v_price_khash,
            'purchase'::wallet.source_kind,
            'mc.lot.purchase:' || p_lot_id,
            'mc.lot',
            NULL,
            mc._derive_idem_key(p_idempotency_key, 'khash')
        );
    END IF;

    INSERT INTO mc.lot_purchase (
        lot_id, buyer_user_id, price_credits, price_khash,
        wallet_credits_ledger_id, wallet_khash_ledger_id,
        idempotency_key
    ) VALUES (
        p_lot_id, p_user_id, v_price_credits, v_price_khash,
        v_credits_ledger_id, v_khash_ledger_id,
        p_idempotency_key
    )
    RETURNING purchase_id INTO v_purchase_id;

    DECLARE v_rowcount INTEGER;
    BEGIN
        UPDATE mc.lot
           SET state = 1,
               owner_user_id = p_user_id
         WHERE lot_id = p_lot_id
           AND state = 0;
        GET DIAGNOSTICS v_rowcount = ROW_COUNT;
        IF v_rowcount <> 1 THEN
            RAISE EXCEPTION 'lot % no longer vacant at purchase commit', p_lot_id
                USING ERRCODE = '22023';
        END IF;
    END;

    RETURN v_purchase_id;
END;
$function$;

ALTER FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION mc.service_purchase_lot(p_lot_id text, p_user_id uuid, p_idempotency_key uuid) TO service_role;

CREATE OR REPLACE FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid DEFAULT gen_random_uuid())
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID := auth.uid();
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'not authenticated' USING ERRCODE = '42501';
    END IF;
    RETURN mc.service_purchase_lot(p_lot_id, v_uid, p_idempotency_key);
END;
$function$;

ALTER FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid) OWNER TO postgres;
REVOKE ALL ON FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION mc.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid) TO service_role;

CREATE OR REPLACE FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid DEFAULT gen_random_uuid())
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER COST 10
 SET search_path TO ''
AS $function$
BEGIN
    IF p_lot_id IS NULL OR btrim(p_lot_id) = '' THEN
        RAISE EXCEPTION 'lot_id cannot be empty' USING ERRCODE = '22004';
    END IF;
    RETURN mc.proxy_purchase_lot(p_lot_id, p_idempotency_key);
END;
$function$;

ALTER FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid) FROM PUBLIC, anon, authenticated;
COMMENT ON FUNCTION public.proxy_purchase_lot(p_lot_id text, p_idempotency_key uuid) IS
    'Authenticated client RPC: charge wallet + flip the vacant lot to owned. Pass a stable p_idempotency_key on retries so network repeats collapse to the original purchase.';
GRANT EXECUTE ON FUNCTION public.proxy_purchase_lot(TEXT, UUID) TO service_role;

CREATE FUNCTION discordsh.service_vanity_renew(
    p_user_id         UUID,
    p_name            TEXT,
    p_months          INTEGER DEFAULT 1,
    p_idempotency_key UUID DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, name TEXT, paid_until TIMESTAMPTZ, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name  TEXT := lower(btrim(coalesce(p_name, '')));
    v_key   UUID := coalesce(p_idempotency_key, gen_random_uuid());
    v_cost  BIGINT;
    v_until TIMESTAMPTZ;
    v_row   discordsh.vanities%ROWTYPE;
    h       RECORD;
BEGIN
    IF p_months IS NULL OR p_months NOT BETWEEN 1 AND 12 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'Renew for 1 to 12 months.';
        RETURN;
    END IF;
    PERFORM discordsh.vanity_lock(v_name);
    SELECT * INTO v_row FROM discordsh.vanities v WHERE v.name = v_name;
    SELECT * INTO h FROM discordsh.vanity_holder(v_name);
    IF v_row.name IS NULL OR h.user_id IS DISTINCT FROM p_user_id THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name is not yours.';
        RETURN;
    END IF;
    IF discordsh.vanity_rent(v_name) = 0 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('discord.sh/%s has no rent to renew: it stays yours while it points at a live listing.', v_name);
        RETURN;
    END IF;
    -- A retry of a renewal that went through answers as it did, unpaid twice.
    -- The key only counts for this holder's own renewal of this name; any
    -- other use of it is refused rather than answered as done.
    IF EXISTS (SELECT 1 FROM wallet.ledger l WHERE l.idempotency_key = v_key) THEN
        IF EXISTS (SELECT 1 FROM wallet.ledger l
                    WHERE l.idempotency_key = v_key
                      AND l.account_id = h.account_id
                      AND l.ref_type = 'discordsh_vanity:' || v_name
                      AND l.delta = -(discordsh.vanity_rent(v_name) * p_months)) THEN
            RETURN QUERY SELECT true, v_name, v_row.paid_until,
                format('discord.sh/%s is paid until %s.', v_name,
                       to_char(v_row.paid_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY'));
        ELSE
            RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
                'That request was already used for something else; try again.';
        END IF;
        RETURN;
    END IF;
    IF discordsh.vanity_state(v_row.paid_until) = 'lapsed' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name has been released.';
        RETURN;
    END IF;

    v_cost := discordsh.vanity_rent(v_name) * p_months;
    BEGIN
        PERFORM wallet.service_debit(h.account_id, 'credits', v_cost, 'purchase',
            format('discord.sh/%s: %s month(s)', v_name, p_months),
            'discordsh_vanity:' || v_name, NULL, v_key);
    EXCEPTION WHEN SQLSTATE '53100' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('Not enough credits: %s month(s) of discord.sh/%s costs %s credits.',
                   p_months, v_name, v_cost);
        RETURN;
    END;

    -- A lapse is not paid for: renewing after it starts from now.
    UPDATE discordsh.vanities v
       SET paid_until = GREATEST(v.paid_until, NOW()) + p_months * INTERVAL '30 days',
           updated_at = NOW()
     WHERE v.name = v_name
    RETURNING v.paid_until INTO v_until;

    RETURN QUERY SELECT true, v_name, v_until,
        format('discord.sh/%s is paid until %s.', v_name,
               to_char(v_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY'));
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_vanity_renew(UUID, TEXT, INTEGER, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_vanity_renew(UUID, TEXT, INTEGER, UUID) TO service_role;
ALTER FUNCTION discordsh.service_vanity_renew(UUID, TEXT, INTEGER, UUID) OWNER TO service_role;

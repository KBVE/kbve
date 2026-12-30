-- migrate:up

-- Credits under an active firecracker hold are not spendable (#136 item 9).
-- firecracker_settle drops its own hold before debiting, so only other holds
-- count against it. The watermark is metered but not yet debited, so the
-- whole hold stays reserved.
CREATE OR REPLACE FUNCTION wallet.firecracker_active_hold_total(p_account_id UUID)
RETURNS BIGINT
LANGUAGE sql STABLE SET search_path = '' AS $$
    SELECT COALESCE(SUM(amount), 0)::BIGINT
    FROM wallet.firecracker_hold
    WHERE account_id = p_account_id;
$$;

CREATE OR REPLACE FUNCTION wallet.service_debit(
    p_account_id      UUID,
    p_currency        wallet.currency_kind,
    p_amount          BIGINT,
    p_source_kind     wallet.source_kind,
    p_reason          TEXT,
    p_ref_type        TEXT,
    p_ref_id          BIGINT,
    p_idempotency_key UUID
)
RETURNS BIGINT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_now           TIMESTAMPTZ := statement_timestamp();
    v_existing_id   BIGINT;
    v_existing_fp   BYTEA;
    v_request_fp    BYTEA;
    v_credits       BIGINT;
    v_after         BIGINT;
    v_ledger_id     BIGINT;
BEGIN
    IF p_account_id IS NULL THEN
        RAISE EXCEPTION 'account_id is required' USING ERRCODE = '22004';
    END IF;
    IF p_currency IS NULL THEN
        RAISE EXCEPTION 'currency is required' USING ERRCODE = '22004';
    END IF;
    IF p_amount IS NULL OR p_amount <= 0 THEN
        RAISE EXCEPTION 'debit amount must be positive' USING ERRCODE = '22023';
    END IF;
    IF p_source_kind IS NULL THEN
        RAISE EXCEPTION 'source_kind is required' USING ERRCODE = '22004';
    END IF;
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key is required' USING ERRCODE = '22004';
    END IF;

    -- Signed delta is negative for debit; fingerprint reflects that.
    v_request_fp := wallet.replay_fingerprint(
        p_account_id, p_currency, -p_amount,
        p_source_kind, p_ref_type, p_ref_id);

    -- Fast-path idempotency check (pre-lock).
    SELECT id, replay_fingerprint INTO v_existing_id, v_existing_fp
    FROM wallet.ledger
    WHERE idempotency_key = p_idempotency_key;
    IF FOUND THEN
        IF v_existing_fp IS DISTINCT FROM v_request_fp THEN
            RAISE EXCEPTION
              'idempotency_key reused with different payload'
                USING ERRCODE = '40001';
        END IF;
        RETURN v_existing_id;
    END IF;

    PERFORM wallet.lock_account(p_account_id);

    -- Re-check after lock: same reasoning as service_credit.
    SELECT id, replay_fingerprint INTO v_existing_id, v_existing_fp
    FROM wallet.ledger
    WHERE idempotency_key = p_idempotency_key;
    IF FOUND THEN
        IF v_existing_fp IS DISTINCT FROM v_request_fp THEN
            RAISE EXCEPTION
              'idempotency_key reused with different payload'
                USING ERRCODE = '40001';
        END IF;
        RETURN v_existing_id;
    END IF;

    -- Debit requires an existing balance row; no implicit create.
    SELECT credits INTO v_credits FROM wallet.balance
        WHERE account_id = p_account_id FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'insufficient funds' USING ERRCODE = '53100';
    END IF;

    IF p_currency = 'credits'
       AND v_credits - wallet.firecracker_active_hold_total(p_account_id) < p_amount THEN
        RAISE EXCEPTION 'insufficient funds' USING ERRCODE = '53100';
    END IF;

    BEGIN
        IF p_currency = 'credits' THEN
            UPDATE wallet.balance
            SET credits = credits - p_amount, updated_at = v_now
            WHERE account_id = p_account_id
            RETURNING credits INTO v_after;
        ELSE
            UPDATE wallet.balance
            SET khash = khash - p_amount, updated_at = v_now
            WHERE account_id = p_account_id
            RETURNING khash INTO v_after;
        END IF;
    EXCEPTION WHEN check_violation THEN
        RAISE EXCEPTION 'insufficient funds' USING ERRCODE = '53100';
    END;

    INSERT INTO wallet.ledger (
        account_id, currency, delta, balance_after,
        source_kind, reason, ref_type, ref_id,
        idempotency_key, replay_fingerprint, created_at
    )
    VALUES (
        p_account_id, p_currency, -p_amount, v_after,
        p_source_kind, p_reason, p_ref_type, p_ref_id,
        p_idempotency_key, v_request_fp, v_now
    )
    RETURNING id INTO v_ledger_id;

    RETURN v_ledger_id;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.firecracker_settle(
    p_vm_id             TEXT,
    p_final_amount      BIGINT,
    p_idempotency_key   UUID,
    p_reason            TEXT DEFAULT NULL
)
RETURNS TABLE (
    status              TEXT,
    ledger_id           BIGINT,
    account_id          UUID,
    reserved_amount     BIGINT,
    debited_amount      BIGINT,
    released_amount     BIGINT
)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_account   UUID;
    v_hold      wallet.firecracker_hold;
    v_debit     BIGINT;
    v_release   BIGINT;
    v_ledger    BIGINT := NULL;
    v_status    TEXT;
BEGIN
    IF p_vm_id IS NULL OR length(p_vm_id) NOT BETWEEN 8 AND 128 THEN
        RAISE EXCEPTION 'vm_id must be 8-128 chars' USING ERRCODE = '22023';
    END IF;
    IF p_final_amount IS NULL OR p_final_amount < 0 THEN
        RAISE EXCEPTION 'final_amount must be >= 0' USING ERRCODE = '22023';
    END IF;
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key is required' USING ERRCODE = '22004';
    END IF;

    SELECT h.account_id INTO v_account
    FROM wallet.firecracker_hold h
    WHERE h.vm_id = p_vm_id;

    IF v_account IS NULL THEN
        status := 'already_missing';
        ledger_id := NULL;
        account_id := NULL;
        reserved_amount := 0;
        debited_amount := 0;
        released_amount := 0;
        RETURN NEXT;
        RETURN;
    END IF;

    PERFORM wallet.lock_account(v_account);

    SELECT * INTO v_hold FROM wallet.firecracker_hold WHERE vm_id = p_vm_id FOR UPDATE;
    IF NOT FOUND THEN
        status := 'already_missing';
        ledger_id := NULL;
        account_id := v_account;
        reserved_amount := 0;
        debited_amount := 0;
        released_amount := 0;
        RETURN NEXT;
        RETURN;
    END IF;

    v_debit := LEAST(p_final_amount, v_hold.amount);
    v_release := v_hold.amount - v_debit;

    DELETE FROM wallet.firecracker_hold WHERE vm_id = p_vm_id;

    IF v_debit > 0 THEN
        v_ledger := wallet.service_debit(
            v_hold.account_id,
            'credits',
            v_debit,
            'firecracker_session',
            p_reason,
            'firecracker',
            NULL,
            p_idempotency_key
        );
        IF p_final_amount > v_hold.amount THEN
            v_status := 'settled_capped';
        ELSE
            v_status := 'settled';
        END IF;
    ELSE
        v_status := 'released_zero_charge';
    END IF;

    status := v_status;
    ledger_id := v_ledger;
    account_id := v_hold.account_id;
    reserved_amount := v_hold.amount;
    debited_amount := v_debit;
    released_amount := v_release;
    RETURN NEXT;
END;
$$;

COMMENT ON FUNCTION wallet.firecracker_settle(TEXT, BIGINT, UUID, TEXT) IS
    'Returns a structured row. status in (settled, settled_capped, released_zero_charge, already_missing). settled_capped fires when p_final_amount > hold.amount — the function still debits the full hold but surfaces the metering overrun for ops. Lock order: initial hold lookup discovers account_id, then wallet.lock_account(account_id) is the account-level serialization boundary before hold lock FOR UPDATE, hold delete, debit, and ledger insert. The hold is deleted before the debit because wallet.service_debit refuses to spend held credits; a failed debit rolls the delete back. Idempotency: while the hold exists, wallet.service_debit dedups on p_idempotency_key via replay_fingerprint. After a successful settle the hold is deleted; retries with the same key return already_missing with ledger_id=NULL — callers needing receipt replay must persist the first response.';

-- migrate:down

CREATE OR REPLACE FUNCTION wallet.firecracker_active_hold_total(p_account_id UUID)
RETURNS BIGINT
LANGUAGE sql STABLE SET search_path = '' AS $$
    SELECT COALESCE(SUM(amount - watermark), 0)::BIGINT
    FROM wallet.firecracker_hold
    WHERE account_id = p_account_id;
$$;

CREATE OR REPLACE FUNCTION wallet.service_debit(
    p_account_id      UUID,
    p_currency        wallet.currency_kind,
    p_amount          BIGINT,
    p_source_kind     wallet.source_kind,
    p_reason          TEXT,
    p_ref_type        TEXT,
    p_ref_id          BIGINT,
    p_idempotency_key UUID
)
RETURNS BIGINT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_now           TIMESTAMPTZ := statement_timestamp();
    v_existing_id   BIGINT;
    v_existing_fp   BYTEA;
    v_request_fp    BYTEA;
    v_after         BIGINT;
    v_ledger_id     BIGINT;
BEGIN
    IF p_account_id IS NULL THEN
        RAISE EXCEPTION 'account_id is required' USING ERRCODE = '22004';
    END IF;
    IF p_currency IS NULL THEN
        RAISE EXCEPTION 'currency is required' USING ERRCODE = '22004';
    END IF;
    IF p_amount IS NULL OR p_amount <= 0 THEN
        RAISE EXCEPTION 'debit amount must be positive' USING ERRCODE = '22023';
    END IF;
    IF p_source_kind IS NULL THEN
        RAISE EXCEPTION 'source_kind is required' USING ERRCODE = '22004';
    END IF;
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key is required' USING ERRCODE = '22004';
    END IF;

    -- Signed delta is negative for debit; fingerprint reflects that.
    v_request_fp := wallet.replay_fingerprint(
        p_account_id, p_currency, -p_amount,
        p_source_kind, p_ref_type, p_ref_id);

    -- Fast-path idempotency check (pre-lock).
    SELECT id, replay_fingerprint INTO v_existing_id, v_existing_fp
    FROM wallet.ledger
    WHERE idempotency_key = p_idempotency_key;
    IF FOUND THEN
        IF v_existing_fp IS DISTINCT FROM v_request_fp THEN
            RAISE EXCEPTION
              'idempotency_key reused with different payload'
                USING ERRCODE = '40001';
        END IF;
        RETURN v_existing_id;
    END IF;

    PERFORM wallet.lock_account(p_account_id);

    -- Re-check after lock: same reasoning as service_credit.
    SELECT id, replay_fingerprint INTO v_existing_id, v_existing_fp
    FROM wallet.ledger
    WHERE idempotency_key = p_idempotency_key;
    IF FOUND THEN
        IF v_existing_fp IS DISTINCT FROM v_request_fp THEN
            RAISE EXCEPTION
              'idempotency_key reused with different payload'
                USING ERRCODE = '40001';
        END IF;
        RETURN v_existing_id;
    END IF;

    -- Debit requires an existing balance row; no implicit create.
    PERFORM 1 FROM wallet.balance WHERE account_id = p_account_id FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'insufficient funds' USING ERRCODE = '53100';
    END IF;

    BEGIN
        IF p_currency = 'credits' THEN
            UPDATE wallet.balance
            SET credits = credits - p_amount, updated_at = v_now
            WHERE account_id = p_account_id
            RETURNING credits INTO v_after;
        ELSE
            UPDATE wallet.balance
            SET khash = khash - p_amount, updated_at = v_now
            WHERE account_id = p_account_id
            RETURNING khash INTO v_after;
        END IF;
    EXCEPTION WHEN check_violation THEN
        RAISE EXCEPTION 'insufficient funds' USING ERRCODE = '53100';
    END;

    INSERT INTO wallet.ledger (
        account_id, currency, delta, balance_after,
        source_kind, reason, ref_type, ref_id,
        idempotency_key, replay_fingerprint, created_at
    )
    VALUES (
        p_account_id, p_currency, -p_amount, v_after,
        p_source_kind, p_reason, p_ref_type, p_ref_id,
        p_idempotency_key, v_request_fp, v_now
    )
    RETURNING id INTO v_ledger_id;

    RETURN v_ledger_id;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.firecracker_settle(
    p_vm_id             TEXT,
    p_final_amount      BIGINT,
    p_idempotency_key   UUID,
    p_reason            TEXT DEFAULT NULL
)
RETURNS TABLE (
    status              TEXT,
    ledger_id           BIGINT,
    account_id          UUID,
    reserved_amount     BIGINT,
    debited_amount      BIGINT,
    released_amount     BIGINT
)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_account   UUID;
    v_hold      wallet.firecracker_hold;
    v_debit     BIGINT;
    v_release   BIGINT;
    v_ledger    BIGINT := NULL;
    v_status    TEXT;
BEGIN
    IF p_vm_id IS NULL OR length(p_vm_id) NOT BETWEEN 8 AND 128 THEN
        RAISE EXCEPTION 'vm_id must be 8-128 chars' USING ERRCODE = '22023';
    END IF;
    IF p_final_amount IS NULL OR p_final_amount < 0 THEN
        RAISE EXCEPTION 'final_amount must be >= 0' USING ERRCODE = '22023';
    END IF;
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key is required' USING ERRCODE = '22004';
    END IF;

    SELECT h.account_id INTO v_account
    FROM wallet.firecracker_hold h
    WHERE h.vm_id = p_vm_id;

    IF v_account IS NULL THEN
        status := 'already_missing';
        ledger_id := NULL;
        account_id := NULL;
        reserved_amount := 0;
        debited_amount := 0;
        released_amount := 0;
        RETURN NEXT;
        RETURN;
    END IF;

    PERFORM wallet.lock_account(v_account);

    SELECT * INTO v_hold FROM wallet.firecracker_hold WHERE vm_id = p_vm_id FOR UPDATE;
    IF NOT FOUND THEN
        status := 'already_missing';
        ledger_id := NULL;
        account_id := v_account;
        reserved_amount := 0;
        debited_amount := 0;
        released_amount := 0;
        RETURN NEXT;
        RETURN;
    END IF;

    v_debit := LEAST(p_final_amount, v_hold.amount);
    v_release := v_hold.amount - v_debit;

    IF v_debit > 0 THEN
        v_ledger := wallet.service_debit(
            v_hold.account_id,
            'credits',
            v_debit,
            'firecracker_session',
            p_reason,
            'firecracker',
            NULL,
            p_idempotency_key
        );
        IF p_final_amount > v_hold.amount THEN
            v_status := 'settled_capped';
        ELSE
            v_status := 'settled';
        END IF;
    ELSE
        v_status := 'released_zero_charge';
    END IF;

    DELETE FROM wallet.firecracker_hold WHERE vm_id = p_vm_id;

    status := v_status;
    ledger_id := v_ledger;
    account_id := v_hold.account_id;
    reserved_amount := v_hold.amount;
    debited_amount := v_debit;
    released_amount := v_release;
    RETURN NEXT;
END;
$$;

COMMENT ON FUNCTION wallet.firecracker_settle(TEXT, BIGINT, UUID, TEXT) IS
    'Returns a structured row. status in (settled, settled_capped, released_zero_charge, already_missing). settled_capped fires when p_final_amount > hold.amount — the function still debits the full hold but surfaces the metering overrun for ops. Lock order: initial hold lookup discovers account_id, then wallet.lock_account(account_id) is the account-level serialization boundary before hold lock FOR UPDATE, debit, ledger insert, and hold delete. Idempotency: while the hold exists, wallet.service_debit dedups on p_idempotency_key via replay_fingerprint. After a successful settle the hold is deleted; retries with the same key return already_missing with ledger_id=NULL — callers needing receipt replay must persist the first response.';

-- migrate:up

-- Contracts in the wallet schema: wallet.contract, its milestones and events,
-- wallet.arbiter, the Contract Escrow account, service_contract_* and the
-- public.proxy_contract_* wrappers. Plan: docs/plans/marketplace-contracts.
-- Mirror: schemas/sql/schema/wallet/wallet_contracts.sql, wallet_core.sql, wallet_audit.sql.
-- The new source_kind values are only named in function bodies, which run
-- after this transaction commits.

ALTER TYPE wallet.source_kind ADD VALUE IF NOT EXISTS 'contract_escrow';
ALTER TYPE wallet.source_kind ADD VALUE IF NOT EXISTS 'contract_release';
ALTER TYPE wallet.source_kind ADD VALUE IF NOT EXISTS 'contract_refund';
ALTER TYPE wallet.source_kind ADD VALUE IF NOT EXISTS 'contract_fee';
ALTER TYPE wallet.source_kind ADD VALUE IF NOT EXISTS 'contract_arbiter_fee';

INSERT INTO wallet.account (id, kind, label)
VALUES ('00000000-0000-0000-0000-000000000003', 'escrow', 'Contract Escrow')
ON CONFLICT (id) DO NOTHING;

INSERT INTO wallet.balance (account_id)
VALUES ('00000000-0000-0000-0000-000000000003')
ON CONFLICT (account_id) DO NOTHING;

INSERT INTO wallet.audit_log (action, target_type, target_id, reason)
SELECT 'account.create_system', 'account', '00000000-0000-0000-0000-000000000003', 'seed: Contract Escrow'
 WHERE NOT EXISTS (
     SELECT 1 FROM wallet.audit_log
      WHERE action = 'account.create_system'
        AND target_id = '00000000-0000-0000-0000-000000000003'
 );

CREATE OR REPLACE FUNCTION wallet.contract_escrow_account_id()
RETURNS UUID
LANGUAGE sql
IMMUTABLE
SET search_path TO ''
AS $$
    SELECT '00000000-0000-0000-0000-000000000003'::UUID;
$$;
REVOKE ALL ON FUNCTION wallet.contract_escrow_account_id() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION wallet.contract_escrow_account_id() TO service_role;
ALTER FUNCTION wallet.contract_escrow_account_id() OWNER TO service_role;

CREATE TYPE wallet.contract_status AS ENUM (
    'proposed', 'active', 'disputed', 'completed', 'cancelled'
);

CREATE TYPE wallet.contract_milestone_status AS ENUM (
    'open', 'submitted', 'released', 'refunded', 'split'
);

CREATE TYPE wallet.contract_role AS ENUM ('poster', 'taker', 'arbiter', 'staff');

CREATE TYPE wallet.contract_event_kind AS ENUM (
    'proposed', 'terms_changed', 'accepted', 'activated',
    'milestone_submitted', 'milestone_released', 'dispute_opened',
    'milestone_decided', 'arbiter_declined', 'escalated',
    'cancel_requested', 'cancelled', 'completed'
);

-- ============================================================================
-- TABLES
-- ============================================================================

CREATE TABLE wallet.arbiter (
    user_id     UUID PRIMARY KEY REFERENCES auth.users(id) ON DELETE NO ACTION,
    granted_by  UUID NOT NULL REFERENCES auth.users(id) ON DELETE NO ACTION,
    granted_at  TIMESTAMPTZ NOT NULL DEFAULT statement_timestamp(),
    revoked_at  TIMESTAMPTZ,
    revoked_by  UUID REFERENCES auth.users(id) ON DELETE NO ACTION,
    CONSTRAINT arbiter_revoked_pair_chk CHECK ((revoked_at IS NULL) = (revoked_by IS NULL))
);

COMMENT ON TABLE wallet.arbiter IS
    'Users staff have allowed to arbitrate contracts. A revoked row cannot be named, accept, or decide.';

CREATE TABLE wallet.contract (
    id                          UUID PRIMARY KEY DEFAULT public.gen_ulid()::uuid,
    ref_no                      BIGINT GENERATED ALWAYS AS IDENTITY UNIQUE,
    gig_id                      UUID REFERENCES jobboard.gigs(id) ON DELETE SET NULL,
    application_id              UUID REFERENCES jobboard.applications(id) ON DELETE SET NULL,
    poster_id                   UUID NOT NULL REFERENCES auth.users(id) ON DELETE NO ACTION,
    taker_id                    UUID NOT NULL REFERENCES auth.users(id) ON DELETE NO ACTION,
    arbiter_id                  UUID REFERENCES auth.users(id) ON DELETE NO ACTION,
    proposed_by                 UUID NOT NULL REFERENCES auth.users(id) ON DELETE NO ACTION,
    currency                    wallet.currency_kind NOT NULL DEFAULT 'credits',
    total                       BIGINT NOT NULL,
    arbiter_fee                 BIGINT NOT NULL DEFAULT 0,
    status                      wallet.contract_status NOT NULL DEFAULT 'proposed',
    terms_version               INTEGER NOT NULL DEFAULT 1,
    poster_accepted_at          TIMESTAMPTZ,
    taker_accepted_at           TIMESTAMPTZ,
    arbiter_accepted_at         TIMESTAMPTZ,
    deadline                    TIMESTAMPTZ,
    activated_at                TIMESTAMPTZ,
    activation_key              UUID,
    escrow_ledger_id            BIGINT REFERENCES wallet.ledger(id),
    dispute_opened_at           TIMESTAMPTZ,
    dispute_deadline            TIMESTAMPTZ,
    escalated_at                TIMESTAMPTZ,
    poster_cancel_requested_at  TIMESTAMPTZ,
    taker_cancel_requested_at   TIMESTAMPTZ,
    fee_settled_at              TIMESTAMPTZ,
    fee_paid                    BOOLEAN,
    fee_ledger_id               BIGINT REFERENCES wallet.ledger(id),
    closed_at                   TIMESTAMPTZ,
    idempotency_key             UUID NOT NULL,
    created_at                  TIMESTAMPTZ NOT NULL DEFAULT statement_timestamp(),
    updated_at                  TIMESTAMPTZ NOT NULL DEFAULT statement_timestamp(),

    CONSTRAINT contract_parties_distinct_chk CHECK (
        poster_id <> taker_id
        AND (arbiter_id IS NULL OR (arbiter_id <> poster_id AND arbiter_id <> taker_id))
    ),
    CONSTRAINT contract_proposer_is_party_chk CHECK (proposed_by IN (poster_id, taker_id)),
    CONSTRAINT contract_total_pos_chk CHECK (total > 0),
    CONSTRAINT contract_fee_cap_chk CHECK (arbiter_fee >= 0 AND arbiter_fee::NUMERIC * 10 <= total),
    CONSTRAINT contract_terms_version_chk CHECK (terms_version >= 1),
    CONSTRAINT contract_arbiter_after_proposed_chk CHECK (status IN ('proposed', 'cancelled') OR arbiter_id IS NOT NULL),
    CONSTRAINT contract_activated_chk CHECK (
        status IN ('proposed', 'cancelled')
        OR (activated_at IS NOT NULL AND escrow_ledger_id IS NOT NULL)
    ),
    CONSTRAINT contract_dispute_chk CHECK (
        status <> 'disputed' OR (dispute_opened_at IS NOT NULL AND dispute_deadline IS NOT NULL)
    ),
    CONSTRAINT contract_fee_settled_chk CHECK (
        (fee_settled_at IS NULL) = (fee_paid IS NULL)
        AND (status NOT IN ('completed', 'cancelled') OR activated_at IS NULL OR fee_settled_at IS NOT NULL)
    )
);

CREATE UNIQUE INDEX wallet_contract_idempotency_uq ON wallet.contract(proposed_by, idempotency_key);
CREATE INDEX wallet_contract_poster_idx  ON wallet.contract(poster_id, created_at DESC, id DESC);
CREATE INDEX wallet_contract_taker_idx   ON wallet.contract(taker_id, created_at DESC, id DESC);
CREATE INDEX wallet_contract_arbiter_idx ON wallet.contract(arbiter_id, created_at DESC, id DESC)
    WHERE arbiter_id IS NOT NULL;
CREATE INDEX wallet_contract_dispute_due_idx ON wallet.contract(dispute_deadline)
    WHERE status = 'disputed' AND escalated_at IS NULL;

COMMENT ON TABLE wallet.contract IS
    'A contract between poster and taker, held in Contract Escrow from activation. ref_no is the ledger ref_id for ref_type contract.';

CREATE TABLE wallet.contract_milestone (
    id                  BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    contract_id         UUID NOT NULL REFERENCES wallet.contract(id) ON DELETE NO ACTION,
    seq                 INTEGER NOT NULL,
    title               TEXT NOT NULL,
    amount              BIGINT NOT NULL,
    status              wallet.contract_milestone_status NOT NULL DEFAULT 'open',
    submitted_at        TIMESTAMPTZ,
    settled_at          TIMESTAMPTZ,
    to_taker            BIGINT,
    to_poster           BIGINT,
    released_ledger_id  BIGINT REFERENCES wallet.ledger(id),
    refund_ledger_id    BIGINT REFERENCES wallet.ledger(id),
    fee_ledger_id       BIGINT REFERENCES wallet.ledger(id),
    settle_key          UUID,

    CONSTRAINT contract_milestone_seq_uq UNIQUE (contract_id, seq),
    CONSTRAINT contract_milestone_seq_chk CHECK (seq >= 1),
    CONSTRAINT contract_milestone_title_chk CHECK (char_length(title) BETWEEN 1 AND 120),
    CONSTRAINT contract_milestone_amount_chk CHECK (amount > 0),
    CONSTRAINT contract_milestone_settled_chk CHECK (
        (status IN ('open', 'submitted')
            AND settled_at IS NULL AND to_taker IS NULL AND to_poster IS NULL)
        OR (status IN ('released', 'refunded', 'split')
            AND settled_at IS NOT NULL
            AND to_taker >= 0 AND to_poster >= 0
            AND to_taker + to_poster = amount
            AND (status <> 'released' OR to_poster = 0)
            AND (status <> 'refunded' OR to_taker = 0)
            AND (status <> 'split' OR (to_taker > 0 AND to_poster > 0)))
    )
);

-- Ledger rows outlive a rollback: start past every ref they hold, so a
-- re-applied contract or milestone never takes an old one's ref.
DO $seq$
BEGIN
    EXECUTE format('ALTER TABLE wallet.contract ALTER COLUMN ref_no RESTART WITH %s',
        (SELECT COALESCE(max(ref_id), 0) + 1 FROM wallet.ledger WHERE ref_type = 'contract'));
    EXECUTE format('ALTER TABLE wallet.contract_milestone ALTER COLUMN id RESTART WITH %s',
        (SELECT COALESCE(max(ref_id), 0) + 1 FROM wallet.ledger WHERE ref_type = 'contract_milestone'));
END
$seq$;

COMMENT ON TABLE wallet.contract_milestone IS
    'A contract''s milestones. Settled once: to_taker + to_poster = amount, the taker''s part before wallet.marketplace_fee.';

CREATE TABLE wallet.contract_event (
    id             BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    contract_id    UUID NOT NULL REFERENCES wallet.contract(id) ON DELETE NO ACTION,
    kind           wallet.contract_event_kind NOT NULL,
    actor_id       UUID,
    actor_role     wallet.contract_role,
    terms_version  INTEGER NOT NULL,
    milestone_seq  INTEGER,
    reason         TEXT,
    ledger_id      BIGINT REFERENCES wallet.ledger(id),
    at             TIMESTAMPTZ NOT NULL DEFAULT statement_timestamp()
);

CREATE INDEX wallet_contract_event_contract_idx ON wallet.contract_event(contract_id, id);

COMMENT ON TABLE wallet.contract_event IS
    'Append-only: one row per contract state change. actor_id is NULL for the dispute sweep.';

CREATE OR REPLACE FUNCTION wallet.trg_contract_event_immutable()
RETURNS TRIGGER LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
    RAISE EXCEPTION 'wallet.contract_event is append-only; % blocked', TG_OP
        USING ERRCODE = '42501';
END;
$$;
REVOKE ALL ON FUNCTION wallet.trg_contract_event_immutable() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION wallet.trg_contract_event_immutable() TO service_role;
ALTER FUNCTION wallet.trg_contract_event_immutable() OWNER TO service_role;

CREATE TRIGGER trg_wallet_contract_event_no_update
    BEFORE UPDATE OR DELETE ON wallet.contract_event
    FOR EACH ROW EXECUTE FUNCTION wallet.trg_contract_event_immutable();

ALTER TABLE wallet.arbiter            ENABLE ROW LEVEL SECURITY;
ALTER TABLE wallet.contract           ENABLE ROW LEVEL SECURITY;
ALTER TABLE wallet.contract_milestone ENABLE ROW LEVEL SECURITY;
ALTER TABLE wallet.contract_event     ENABLE ROW LEVEL SECURITY;
ALTER TABLE wallet.arbiter            FORCE  ROW LEVEL SECURITY;
ALTER TABLE wallet.contract           FORCE  ROW LEVEL SECURITY;
ALTER TABLE wallet.contract_milestone FORCE  ROW LEVEL SECURITY;
ALTER TABLE wallet.contract_event     FORCE  ROW LEVEL SECURITY;

CREATE POLICY "service_role_full_access" ON wallet.arbiter
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY "service_role_full_access" ON wallet.contract
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY "service_role_full_access" ON wallet.contract_milestone
    FOR ALL TO service_role USING (true) WITH CHECK (true);
CREATE POLICY "service_role_full_access" ON wallet.contract_event
    FOR ALL TO service_role USING (true) WITH CHECK (true);

REVOKE ALL ON wallet.arbiter, wallet.contract, wallet.contract_milestone, wallet.contract_event
    FROM PUBLIC, anon, authenticated;
GRANT ALL ON wallet.arbiter, wallet.contract, wallet.contract_milestone, wallet.contract_event
    TO service_role;

-- ============================================================================
-- INTERNAL HELPERS
-- ============================================================================

CREATE OR REPLACE FUNCTION wallet.contract_user_account(p_user_id UUID)
RETURNS UUID
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_id UUID;
BEGIN
    SELECT id INTO v_id FROM wallet.account WHERE kind = 'user' AND user_id = p_user_id;
    IF v_id IS NULL THEN
        RAISE EXCEPTION 'user % has no wallet account', p_user_id USING ERRCODE = 'WLT01';
    END IF;
    RETURN v_id;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.contract_arbiter_eligible(p_user_id UUID)
RETURNS BOOLEAN
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
    SELECT EXISTS (
        SELECT 1 FROM wallet.arbiter WHERE user_id = p_user_id AND revoked_at IS NULL
    );
$$;

CREATE OR REPLACE FUNCTION wallet.contract_staff_can(p_user_id UUID, p_flags INTEGER)
RETURNS BOOLEAN
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
    SELECT p_user_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM staff.members
         WHERE user_id = p_user_id
           AND (permissions & (p_flags | x'40000000'::int)) <> 0
    );
$$;

CREATE OR REPLACE FUNCTION wallet.contract_role_of(p_contract wallet.contract, p_user_id UUID)
RETURNS wallet.contract_role
LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
    SELECT CASE
        WHEN p_user_id IS NULL THEN NULL
        WHEN p_user_id = p_contract.poster_id  THEN 'poster'::wallet.contract_role
        WHEN p_user_id = p_contract.taker_id   THEN 'taker'::wallet.contract_role
        WHEN p_user_id = p_contract.arbiter_id THEN 'arbiter'::wallet.contract_role
    END;
$$;

-- Returns the milestones' total; raises unless 1 to 100 rows of {title, amount}.
CREATE OR REPLACE FUNCTION wallet.contract_check_milestones(p_milestones JSONB)
RETURNS BIGINT
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
DECLARE
    v_row   JSONB;
    v_title TEXT;
    v_sum   NUMERIC := 0;
BEGIN
    IF p_milestones IS NULL OR jsonb_typeof(p_milestones) <> 'array'
       OR jsonb_array_length(p_milestones) NOT BETWEEN 1 AND 100 THEN
        RAISE EXCEPTION 'milestones must be an array of 1 to 100 entries' USING ERRCODE = '22023';
    END IF;
    FOR v_row IN SELECT value FROM jsonb_array_elements(p_milestones) LOOP
        IF jsonb_typeof(v_row) IS DISTINCT FROM 'object'
           OR jsonb_typeof(v_row -> 'title') IS DISTINCT FROM 'string'
           OR jsonb_typeof(v_row -> 'amount') IS DISTINCT FROM 'number' THEN
            RAISE EXCEPTION 'each milestone needs a string title and a numeric amount'
                USING ERRCODE = '22023';
        END IF;
        v_title := btrim(v_row ->> 'title');
        IF char_length(v_title) NOT BETWEEN 1 AND 120 THEN
            RAISE EXCEPTION 'milestone title must be 1 to 120 characters' USING ERRCODE = '22023';
        END IF;
        IF (v_row ->> 'amount')::NUMERIC <= 0
           OR (v_row ->> 'amount')::NUMERIC <> trunc((v_row ->> 'amount')::NUMERIC)
           OR (v_row ->> 'amount')::NUMERIC > 9223372036854775807 THEN
            RAISE EXCEPTION 'milestone amount must be a positive whole number' USING ERRCODE = '22023';
        END IF;
        v_sum := v_sum + (v_row ->> 'amount')::NUMERIC;
    END LOOP;
    IF v_sum > 9223372036854775807 THEN
        RAISE EXCEPTION 'milestone total overflows' USING ERRCODE = '22003';
    END IF;
    RETURN v_sum::BIGINT;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.contract_check_fee(p_total BIGINT, p_fee BIGINT)
RETURNS VOID
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
BEGIN
    IF p_fee IS NULL OR p_fee < 0 OR p_fee::NUMERIC * 10 > p_total THEN
        RAISE EXCEPTION 'arbiter_fee must be between 0 and 10%% of total' USING ERRCODE = '22023';
    END IF;
    IF p_total::NUMERIC + p_fee > 9223372036854775807 THEN
        RAISE EXCEPTION 'total plus arbiter_fee overflows' USING ERRCODE = '22003';
    END IF;
END;
$$;

-- Owned by postgres: service_role cannot read jobboard. A gig must be the
-- poster's, an application the taker's on one of the poster's gigs.
CREATE OR REPLACE FUNCTION wallet.jobboard_contract_link_check(
    p_gig_id UUID, p_application_id UUID, p_poster UUID, p_taker UUID
)
RETURNS VOID
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    IF p_gig_id IS NOT NULL
       AND NOT EXISTS (SELECT 1 FROM jobboard.gigs WHERE id = p_gig_id AND poster_id = p_poster) THEN
        RAISE EXCEPTION 'gig % is not the poster''s', p_gig_id USING ERRCODE = 'P2004';
    END IF;
    IF p_application_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM jobboard.applications a
          JOIN jobboard.gigs g ON g.id = a.gig_id
         WHERE a.id = p_application_id AND a.applicant_id = p_taker AND g.poster_id = p_poster
           AND (p_gig_id IS NULL OR a.gig_id = p_gig_id)
    ) THEN
        RAISE EXCEPTION 'application % is not the taker''s on the poster''s gig', p_application_id
            USING ERRCODE = 'P2004';
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION wallet.jobboard_contract_link_check(UUID, UUID, UUID, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION wallet.jobboard_contract_link_check(UUID, UUID, UUID, UUID) TO service_role;
ALTER FUNCTION wallet.jobboard_contract_link_check(UUID, UUID, UUID, UUID) OWNER TO postgres;

CREATE OR REPLACE FUNCTION wallet.contract_check_arbiter(p_arbiter UUID, p_poster UUID, p_taker UUID)
RETURNS VOID
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    IF p_arbiter IS NULL THEN
        RAISE EXCEPTION 'arbiter_id is required' USING ERRCODE = '22004';
    END IF;
    IF p_arbiter IN (p_poster, p_taker) THEN
        RAISE EXCEPTION 'poster, taker and arbiter must be three different users'
            USING ERRCODE = 'P2004';
    END IF;
    IF NOT wallet.contract_arbiter_eligible(p_arbiter) THEN
        RAISE EXCEPTION 'user % is not an arbiter', p_arbiter USING ERRCODE = 'P2006';
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.contract_log(
    p_contract_id UUID,
    p_kind        wallet.contract_event_kind,
    p_actor_id    UUID,
    p_actor_role  wallet.contract_role,
    p_version     INTEGER,
    p_seq         INTEGER,
    p_reason      TEXT,
    p_ledger_id   BIGINT
)
RETURNS BIGINT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_id BIGINT;
BEGIN
    INSERT INTO wallet.contract_event (
        contract_id, kind, actor_id, actor_role, terms_version, milestone_seq, reason, ledger_id
    ) VALUES (
        p_contract_id, p_kind, p_actor_id, p_actor_role, p_version, p_seq, p_reason, p_ledger_id
    ) RETURNING id INTO v_id;
    RETURN v_id;
END;
$$;

-- service_transfer, with both ledger ids back. Locks in canonical order like it.
CREATE OR REPLACE FUNCTION wallet.contract_move(
    p_from        UUID,
    p_to          UUID,
    p_currency    wallet.currency_kind,
    p_amount      BIGINT,
    p_source_kind wallet.source_kind,
    p_reason      TEXT,
    p_ref_type    TEXT,
    p_ref_id      BIGINT,
    p_key         UUID,
    OUT debit_ledger_id  BIGINT,
    OUT credit_ledger_id BIGINT
)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    IF p_from = p_to THEN
        RAISE EXCEPTION 'from and to accounts must differ' USING ERRCODE = '22023';
    END IF;
    PERFORM wallet.lock_account(LEAST(p_from, p_to));
    PERFORM wallet.lock_account(GREATEST(p_from, p_to));
    debit_ledger_id := wallet.service_debit(
        p_from, p_currency, p_amount, p_source_kind, p_reason, p_ref_type, p_ref_id,
        extensions.uuid_generate_v5(p_key, 'debit'));
    credit_ledger_id := wallet.service_credit(
        p_to, p_currency, p_amount, p_source_kind, p_reason, p_ref_type, p_ref_id,
        extensions.uuid_generate_v5(p_key, 'credit'));
END;
$$;

-- Every account a settlement can touch, locked in one sorted order before any move.
CREATE OR REPLACE FUNCTION wallet.contract_lock_accounts(p_contract wallet.contract)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_id UUID;
BEGIN
    FOR v_id IN
        SELECT DISTINCT a.id FROM unnest(ARRAY[
            wallet.contract_escrow_account_id(),
            wallet.treasury_account_id(),
            wallet.contract_user_account(p_contract.poster_id),
            wallet.contract_user_account(p_contract.taker_id),
            CASE WHEN p_contract.arbiter_id IS NOT NULL
                 THEN wallet.contract_user_account(p_contract.arbiter_id) END
        ]) AS a(id)
         WHERE a.id IS NOT NULL
         ORDER BY a.id
    LOOP
        PERFORM wallet.lock_account(v_id);
    END LOOP;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.contract_key(p_label TEXT)
RETURNS UUID
LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
    SELECT extensions.uuid_generate_v5(extensions.uuid_ns_url(), 'wallet.contract.' || p_label);
$$;

-- Pays a milestone out of escrow: to_taker less the marketplace fee to the
-- taker, the fee to treasury, the rest back to the poster.
CREATE OR REPLACE FUNCTION wallet.contract_settle_milestone(
    p_contract  wallet.contract,
    p_seq       INTEGER,
    p_to_taker  BIGINT,
    p_key       UUID
)
RETURNS wallet.contract_milestone
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_ms         wallet.contract_milestone%ROWTYPE;
    v_escrow     UUID := wallet.contract_escrow_account_id();
    v_fee        BIGINT := 0;
    v_to_poster  BIGINT;
    v_taker_l    BIGINT;
    v_poster_l   BIGINT;
    v_fee_l      BIGINT;
BEGIN
    SELECT * INTO v_ms FROM wallet.contract_milestone
     WHERE contract_id = p_contract.id AND seq = p_seq FOR UPDATE;
    IF v_ms.id IS NULL THEN
        RAISE EXCEPTION 'milestone % not found', p_seq USING ERRCODE = 'P2001';
    END IF;
    IF v_ms.status NOT IN ('open', 'submitted') THEN
        RAISE EXCEPTION 'milestone % is already settled (%)', p_seq, v_ms.status
            USING ERRCODE = 'P2007';
    END IF;
    IF p_to_taker IS NULL OR p_to_taker < 0 OR p_to_taker > v_ms.amount THEN
        RAISE EXCEPTION 'to_taker must be between 0 and %', v_ms.amount USING ERRCODE = '22023';
    END IF;
    v_to_poster := v_ms.amount - p_to_taker;

    IF p_to_taker > 0 THEN
        v_fee := wallet.marketplace_fee(p_to_taker);
        SELECT m.credit_ledger_id INTO v_taker_l FROM wallet.contract_move(
            v_escrow, wallet.contract_user_account(p_contract.taker_id), p_contract.currency,
            p_to_taker - v_fee, 'contract_release'::wallet.source_kind,
            'contract milestone to taker', 'contract_milestone', v_ms.id,
            wallet.contract_key('milestone.taker:' || p_contract.id || ':' || v_ms.id)) m;
        IF v_fee > 0 THEN
            SELECT m.credit_ledger_id INTO v_fee_l FROM wallet.contract_move(
                v_escrow, wallet.treasury_account_id(), p_contract.currency,
                v_fee, 'contract_fee'::wallet.source_kind,
                'contract milestone fee', 'contract_milestone', v_ms.id,
                wallet.contract_key('milestone.fee:' || p_contract.id || ':' || v_ms.id)) m;
        END IF;
    END IF;
    IF v_to_poster > 0 THEN
        SELECT m.credit_ledger_id INTO v_poster_l FROM wallet.contract_move(
            v_escrow, wallet.contract_user_account(p_contract.poster_id), p_contract.currency,
            v_to_poster, 'contract_refund'::wallet.source_kind,
            'contract milestone to poster', 'contract_milestone', v_ms.id,
            wallet.contract_key('milestone.poster:' || p_contract.id || ':' || v_ms.id)) m;
    END IF;

    UPDATE wallet.contract_milestone
       SET status = CASE
               WHEN v_to_poster = 0 THEN 'released'
               WHEN p_to_taker = 0 THEN 'refunded'
               ELSE 'split'
           END::wallet.contract_milestone_status,
           settled_at = statement_timestamp(),
           to_taker = p_to_taker,
           to_poster = v_to_poster,
           released_ledger_id = v_taker_l,
           refund_ledger_id = v_poster_l,
           fee_ledger_id = v_fee_l,
           settle_key = p_key
     WHERE id = v_ms.id
     RETURNING * INTO v_ms;
    RETURN v_ms;
END;
$$;

-- Settles the arbiter fee once: paid to the arbiter, or refunded to the poster.
CREATE OR REPLACE FUNCTION wallet.contract_settle_fee(p_contract wallet.contract, p_pay BOOLEAN)
RETURNS BIGINT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_ledger BIGINT;
BEGIN
    IF p_contract.fee_settled_at IS NOT NULL THEN
        RETURN p_contract.fee_ledger_id;
    END IF;
    IF p_contract.arbiter_fee > 0 THEN
        SELECT m.credit_ledger_id INTO v_ledger FROM wallet.contract_move(
            wallet.contract_escrow_account_id(),
            wallet.contract_user_account(
                CASE WHEN p_pay THEN p_contract.arbiter_id ELSE p_contract.poster_id END),
            p_contract.currency, p_contract.arbiter_fee,
            CASE WHEN p_pay THEN 'contract_arbiter_fee' ELSE 'contract_refund' END::wallet.source_kind,
            CASE WHEN p_pay THEN 'contract arbiter fee' ELSE 'contract arbiter fee refund' END,
            'contract', p_contract.ref_no,
            wallet.contract_key('fee:' || p_contract.id)) m;
    END IF;
    UPDATE wallet.contract
       SET fee_settled_at = statement_timestamp(),
           fee_paid = p_pay,
           fee_ledger_id = v_ledger,
           updated_at = statement_timestamp()
     WHERE id = p_contract.id;
    RETURN v_ledger;
END;
$$;

-- Completes the contract once no milestone is left open or submitted.
CREATE OR REPLACE FUNCTION wallet.contract_complete_if_done(p_contract_id UUID, p_actor UUID, p_role wallet.contract_role)
RETURNS BOOLEAN
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c      wallet.contract%ROWTYPE;
    v_ledger BIGINT;
BEGIN
    IF EXISTS (
        SELECT 1 FROM wallet.contract_milestone
         WHERE contract_id = p_contract_id AND status IN ('open', 'submitted')
    ) THEN
        RETURN FALSE;
    END IF;
    SELECT * INTO v_c FROM wallet.contract WHERE id = p_contract_id;
    v_ledger := wallet.contract_settle_fee(v_c, FALSE);
    UPDATE wallet.contract
       SET status = 'completed', closed_at = statement_timestamp(), updated_at = statement_timestamp()
     WHERE id = p_contract_id;
    PERFORM wallet.contract_log(p_contract_id, 'completed', p_actor, p_role,
        v_c.terms_version, NULL, NULL, CASE WHEN v_c.fee_settled_at IS NULL THEN v_ledger END);
    RETURN TRUE;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.contract_escalate(p_contract wallet.contract, p_actor UUID, p_role wallet.contract_role, p_reason TEXT)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    UPDATE wallet.contract
       SET escalated_at = statement_timestamp(), updated_at = statement_timestamp()
     WHERE id = p_contract.id AND escalated_at IS NULL;
    IF FOUND THEN
        PERFORM wallet.contract_log(p_contract.id, 'escalated', p_actor, p_role,
            p_contract.terms_version, NULL, p_reason, NULL);
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.contract_lock(p_contract_id UUID)
RETURNS wallet.contract
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c wallet.contract%ROWTYPE;
BEGIN
    IF p_contract_id IS NULL THEN
        RAISE EXCEPTION 'contract_id is required' USING ERRCODE = '22004';
    END IF;
    SELECT * INTO v_c FROM wallet.contract WHERE id = p_contract_id FOR UPDATE;
    IF v_c.id IS NULL THEN
        RAISE EXCEPTION 'contract % not found', p_contract_id USING ERRCODE = 'P2001';
    END IF;
    RETURN v_c;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.contract_json(p_contract_id UUID)
RETURNS JSONB
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
    SELECT jsonb_build_object(
        'contract_id', c.id,
        'gig_id', c.gig_id,
        'application_id', c.application_id,
        'poster_id', c.poster_id,
        'taker_id', c.taker_id,
        'arbiter_id', c.arbiter_id,
        'currency', c.currency,
        'total', c.total,
        'arbiter_fee', c.arbiter_fee,
        'status', c.status,
        'terms_version', c.terms_version,
        'poster_accepted_at', c.poster_accepted_at,
        'taker_accepted_at', c.taker_accepted_at,
        'arbiter_accepted_at', c.arbiter_accepted_at,
        'deadline', c.deadline,
        'activated_at', c.activated_at,
        'dispute_opened_at', c.dispute_opened_at,
        'dispute_deadline', c.dispute_deadline,
        'escalated', c.escalated_at IS NOT NULL,
        'poster_cancel_requested_at', c.poster_cancel_requested_at,
        'taker_cancel_requested_at', c.taker_cancel_requested_at,
        'created_at', c.created_at,
        'updated_at', c.updated_at,
        'milestones', COALESCE((
            SELECT jsonb_agg(jsonb_build_object(
                'seq', m.seq,
                'title', m.title,
                'amount', m.amount,
                'status', m.status,
                'submitted_at', m.submitted_at,
                'settled_at', m.settled_at,
                'to_taker', m.to_taker,
                'to_poster', m.to_poster
            ) ORDER BY m.seq)
              FROM wallet.contract_milestone m
             WHERE m.contract_id = c.id
        ), '[]'::jsonb)
    )
      FROM wallet.contract c
     WHERE c.id = p_contract_id;
$$;

-- Each currency's Contract Escrow balance beside what active and disputed
-- contracts still hold. Rows where they differ are drift.
CREATE OR REPLACE FUNCTION wallet.service_contract_escrow_check()
RETURNS TABLE(currency wallet.currency_kind, balance BIGINT, held BIGINT)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
    WITH held AS (
        SELECT c.currency,
               COALESCE(SUM(m.amount) FILTER (WHERE m.status IN ('open', 'submitted')), 0) AS ms
          FROM wallet.contract c
          JOIN wallet.contract_milestone m ON m.contract_id = c.id
         WHERE c.status IN ('active', 'disputed')
         GROUP BY c.currency
    ), fees AS (
        SELECT c.currency, SUM(c.arbiter_fee) AS fee
          FROM wallet.contract c
         WHERE c.status IN ('active', 'disputed') AND c.fee_settled_at IS NULL
         GROUP BY c.currency
    )
    SELECT k.currency,
           CASE k.currency WHEN 'credits' THEN b.credits ELSE b.khash END,
           (COALESCE(h.ms, 0) + COALESCE(f.fee, 0))::BIGINT
      FROM unnest(enum_range(NULL::wallet.currency_kind)) AS k(currency)
      JOIN wallet.balance b ON b.account_id = wallet.contract_escrow_account_id()
      LEFT JOIN held h ON h.currency = k.currency
      LEFT JOIN fees f ON f.currency = k.currency;
$$;

-- ============================================================================
-- ARBITER GRANTS
-- ============================================================================

-- Staff with USER_MANAGE (0x800) grant and revoke arbiters.
CREATE OR REPLACE FUNCTION wallet.service_grant_arbiter(p_actor_id UUID, p_user_id UUID, p_reason TEXT DEFAULT NULL)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    IF p_actor_id IS NULL OR p_user_id IS NULL THEN
        RAISE EXCEPTION 'actor_id and user_id are required' USING ERRCODE = '22004';
    END IF;
    PERFORM staff._check_actor_permission(p_actor_id, x'00000800'::int);
    IF p_actor_id = p_user_id THEN
        RAISE EXCEPTION 'staff cannot grant arbiter to themselves' USING ERRCODE = 'P2003';
    END IF;
    PERFORM wallet.contract_user_account(p_user_id);

    INSERT INTO wallet.arbiter (user_id, granted_by)
    VALUES (p_user_id, p_actor_id)
    ON CONFLICT (user_id) DO UPDATE
       SET granted_by = EXCLUDED.granted_by,
           granted_at = statement_timestamp(),
           revoked_at = NULL,
           revoked_by = NULL
     WHERE wallet.arbiter.revoked_at IS NOT NULL;

    INSERT INTO wallet.audit_log (actor_user_id, action, target_type, target_id, reason)
    VALUES (p_actor_id, 'contract.arbiter_grant', 'user', p_user_id::TEXT, p_reason);
END;
$$;

-- Revoking escalates the arbiter's open disputes to staff.
CREATE OR REPLACE FUNCTION wallet.service_revoke_arbiter(p_actor_id UUID, p_user_id UUID, p_reason TEXT DEFAULT NULL)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c wallet.contract%ROWTYPE;
BEGIN
    IF p_actor_id IS NULL OR p_user_id IS NULL THEN
        RAISE EXCEPTION 'actor_id and user_id are required' USING ERRCODE = '22004';
    END IF;
    PERFORM staff._check_actor_permission(p_actor_id, x'00000800'::int);
    UPDATE wallet.arbiter
       SET revoked_at = statement_timestamp(), revoked_by = p_actor_id
     WHERE user_id = p_user_id AND revoked_at IS NULL;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'user % is not an arbiter', p_user_id USING ERRCODE = 'P2006';
    END IF;

    FOR v_c IN
        SELECT * FROM wallet.contract
         WHERE arbiter_id = p_user_id AND status = 'disputed' AND escalated_at IS NULL
         ORDER BY id
         FOR UPDATE
    LOOP
        PERFORM wallet.contract_escalate(v_c, p_actor_id, 'staff', 'arbiter revoked');
    END LOOP;

    INSERT INTO wallet.audit_log (actor_user_id, action, target_type, target_id, reason)
    VALUES (p_actor_id, 'contract.arbiter_revoke', 'user', p_user_id::TEXT, p_reason);
END;
$$;

-- ============================================================================
-- SERVICE RPCs — explicit user ids, service_role only
-- ============================================================================

-- The caller is the poster or the taker and accepts what it proposes.
CREATE OR REPLACE FUNCTION wallet.service_contract_propose(
    p_actor_id        UUID,
    p_as_role         wallet.contract_role,
    p_counterparty_id UUID,
    p_arbiter_id      UUID,
    p_currency        wallet.currency_kind,
    p_milestones      JSONB,
    p_arbiter_fee     BIGINT,
    p_deadline        TIMESTAMPTZ,
    p_gig_id          UUID,
    p_application_id  UUID,
    p_idempotency_key UUID
)
RETURNS UUID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_id     UUID;
    v_poster UUID;
    v_taker  UUID;
    v_total  BIGINT;
    v_fee    BIGINT := COALESCE(p_arbiter_fee, 0);
    v_now    TIMESTAMPTZ := statement_timestamp();
BEGIN
    IF p_actor_id IS NULL OR p_counterparty_id IS NULL OR p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'actor_id, counterparty_id and idempotency_key are required'
            USING ERRCODE = '22004';
    END IF;

    SELECT id INTO v_id FROM wallet.contract
     WHERE proposed_by = p_actor_id AND idempotency_key = p_idempotency_key;
    IF v_id IS NOT NULL THEN
        RETURN v_id;
    END IF;

    IF p_as_role = 'poster' THEN
        v_poster := p_actor_id; v_taker := p_counterparty_id;
    ELSIF p_as_role = 'taker' THEN
        v_poster := p_counterparty_id; v_taker := p_actor_id;
    ELSE
        RAISE EXCEPTION 'as_role must be poster or taker' USING ERRCODE = '22023';
    END IF;
    IF v_poster = v_taker THEN
        RAISE EXCEPTION 'poster, taker and arbiter must be three different users'
            USING ERRCODE = 'P2004';
    END IF;
    PERFORM wallet.contract_check_arbiter(p_arbiter_id, v_poster, v_taker);
    PERFORM wallet.contract_user_account(v_poster);
    PERFORM wallet.contract_user_account(v_taker);
    PERFORM wallet.contract_user_account(p_arbiter_id);

    v_total := wallet.contract_check_milestones(p_milestones);
    PERFORM wallet.contract_check_fee(v_total, v_fee);
    IF p_deadline IS NOT NULL AND p_deadline <= v_now THEN
        RAISE EXCEPTION 'deadline must be in the future' USING ERRCODE = '22023';
    END IF;
    PERFORM wallet.jobboard_contract_link_check(p_gig_id, p_application_id, v_poster, v_taker);

    INSERT INTO wallet.contract (
        gig_id, application_id, poster_id, taker_id, arbiter_id, proposed_by,
        currency, total, arbiter_fee, deadline, idempotency_key,
        poster_accepted_at, taker_accepted_at
    ) VALUES (
        p_gig_id, p_application_id, v_poster, v_taker, p_arbiter_id, p_actor_id,
        COALESCE(p_currency, 'credits'), v_total, v_fee, p_deadline, p_idempotency_key,
        CASE WHEN p_as_role = 'poster' THEN v_now END,
        CASE WHEN p_as_role = 'taker' THEN v_now END
    )
    ON CONFLICT (proposed_by, idempotency_key) DO NOTHING
    RETURNING id INTO v_id;
    IF v_id IS NULL THEN
        SELECT id INTO v_id FROM wallet.contract
         WHERE proposed_by = p_actor_id AND idempotency_key = p_idempotency_key;
        RETURN v_id;
    END IF;

    INSERT INTO wallet.contract_milestone (contract_id, seq, title, amount)
    SELECT v_id, e.ord::INTEGER, btrim(e.value ->> 'title'), (e.value ->> 'amount')::NUMERIC::BIGINT
      FROM jsonb_array_elements(p_milestones) WITH ORDINALITY AS e(value, ord);

    PERFORM wallet.contract_log(v_id, 'proposed', p_actor_id, p_as_role, 1, NULL, NULL, NULL);
    RETURN v_id;
END;
$$;

-- Poster or taker, while proposed. NULL arguments keep the current value.
CREATE OR REPLACE FUNCTION wallet.service_contract_change_terms(
    p_actor_id      UUID,
    p_contract_id   UUID,
    p_terms_version INTEGER,
    p_arbiter_id    UUID,
    p_milestones    JSONB,
    p_arbiter_fee   BIGINT,
    p_deadline      TIMESTAMPTZ
)
RETURNS INTEGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c       wallet.contract%ROWTYPE := wallet.contract_lock(p_contract_id);
    v_role    wallet.contract_role := wallet.contract_role_of(v_c, p_actor_id);
    v_arbiter UUID := COALESCE(p_arbiter_id, v_c.arbiter_id);
    v_total   BIGINT := v_c.total;
    v_fee     BIGINT := COALESCE(p_arbiter_fee, v_c.arbiter_fee);
    v_now     TIMESTAMPTZ := statement_timestamp();
    v_version INTEGER := v_c.terms_version + 1;
BEGIN
    IF v_role IS NULL OR v_role NOT IN ('poster', 'taker') THEN
        RAISE EXCEPTION 'only the poster or taker changes terms' USING ERRCODE = 'P2003';
    END IF;
    IF v_c.status <> 'proposed' THEN
        RAISE EXCEPTION 'contract is %; terms are fixed', v_c.status USING ERRCODE = 'P2002';
    END IF;
    IF p_terms_version IS DISTINCT FROM v_c.terms_version THEN
        RAISE EXCEPTION 'terms_version % is stale; current is %', p_terms_version, v_c.terms_version
            USING ERRCODE = 'P2005';
    END IF;
    IF p_arbiter_id IS NULL AND p_milestones IS NULL AND p_arbiter_fee IS NULL AND p_deadline IS NULL THEN
        RAISE EXCEPTION 'nothing to change' USING ERRCODE = '22023';
    END IF;

    PERFORM wallet.contract_check_arbiter(v_arbiter, v_c.poster_id, v_c.taker_id);
    PERFORM wallet.contract_user_account(v_arbiter);
    IF p_milestones IS NOT NULL THEN
        v_total := wallet.contract_check_milestones(p_milestones);
    END IF;
    PERFORM wallet.contract_check_fee(v_total, v_fee);
    IF p_deadline IS NOT NULL AND p_deadline <= v_now THEN
        RAISE EXCEPTION 'deadline must be in the future' USING ERRCODE = '22023';
    END IF;

    IF p_milestones IS NOT NULL THEN
        DELETE FROM wallet.contract_milestone WHERE contract_id = v_c.id;
        INSERT INTO wallet.contract_milestone (contract_id, seq, title, amount)
        SELECT v_c.id, e.ord::INTEGER, btrim(e.value ->> 'title'), (e.value ->> 'amount')::NUMERIC::BIGINT
          FROM jsonb_array_elements(p_milestones) WITH ORDINALITY AS e(value, ord);
    END IF;

    UPDATE wallet.contract
       SET arbiter_id = v_arbiter,
           total = v_total,
           arbiter_fee = v_fee,
           deadline = COALESCE(p_deadline, deadline),
           terms_version = v_version,
           poster_accepted_at = NULL,
           taker_accepted_at = NULL,
           arbiter_accepted_at = NULL,
           updated_at = v_now
     WHERE id = v_c.id;

    PERFORM wallet.contract_log(v_c.id, 'terms_changed', p_actor_id, v_role, v_version, NULL, NULL, NULL);
    RETURN v_version;
END;
$$;

-- The last of the three acceptances activates the contract and escrows
-- total + arbiter_fee from the poster.
CREATE OR REPLACE FUNCTION wallet.service_contract_accept(
    p_actor_id        UUID,
    p_contract_id     UUID,
    p_terms_version   INTEGER,
    p_idempotency_key UUID
)
RETURNS wallet.contract_status
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c      wallet.contract%ROWTYPE := wallet.contract_lock(p_contract_id);
    v_role   wallet.contract_role := wallet.contract_role_of(v_c, p_actor_id);
    v_now    TIMESTAMPTZ := statement_timestamp();
    v_sum    BIGINT;
    v_ledger BIGINT;
BEGIN
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key is required' USING ERRCODE = '22004';
    END IF;
    IF v_role IS NULL THEN
        RAISE EXCEPTION 'caller is not a party to this contract' USING ERRCODE = 'P2003';
    END IF;
    IF p_terms_version IS DISTINCT FROM v_c.terms_version THEN
        RAISE EXCEPTION 'terms_version % is stale; current is %', p_terms_version, v_c.terms_version
            USING ERRCODE = 'P2005';
    END IF;
    IF v_c.status <> 'proposed' THEN
        IF v_c.activated_at IS NOT NULL THEN
            RETURN v_c.status;
        END IF;
        RAISE EXCEPTION 'contract is %; nothing to accept', v_c.status USING ERRCODE = 'P2002';
    END IF;
    IF v_role = 'arbiter' AND NOT wallet.contract_arbiter_eligible(p_actor_id) THEN
        RAISE EXCEPTION 'user % is not an arbiter', p_actor_id USING ERRCODE = 'P2006';
    END IF;
    IF v_c.deadline IS NOT NULL AND v_c.deadline <= v_now THEN
        RAISE EXCEPTION 'contract deadline has passed; propose new terms' USING ERRCODE = 'P2002';
    END IF;

    IF (v_role = 'poster' AND v_c.poster_accepted_at IS NULL)
       OR (v_role = 'taker' AND v_c.taker_accepted_at IS NULL)
       OR (v_role = 'arbiter' AND v_c.arbiter_accepted_at IS NULL) THEN
        UPDATE wallet.contract
           SET poster_accepted_at  = CASE WHEN v_role = 'poster'  THEN v_now ELSE poster_accepted_at END,
               taker_accepted_at   = CASE WHEN v_role = 'taker'   THEN v_now ELSE taker_accepted_at END,
               arbiter_accepted_at = CASE WHEN v_role = 'arbiter' THEN v_now ELSE arbiter_accepted_at END,
               updated_at = v_now
         WHERE id = v_c.id
         RETURNING * INTO v_c;
        PERFORM wallet.contract_log(v_c.id, 'accepted', p_actor_id, v_role, v_c.terms_version, NULL, NULL, NULL);
    END IF;

    IF v_c.poster_accepted_at IS NULL OR v_c.taker_accepted_at IS NULL OR v_c.arbiter_accepted_at IS NULL THEN
        RETURN v_c.status;
    END IF;

    PERFORM wallet.contract_check_arbiter(v_c.arbiter_id, v_c.poster_id, v_c.taker_id);
    SELECT COALESCE(SUM(amount), 0) INTO v_sum FROM wallet.contract_milestone WHERE contract_id = v_c.id;
    IF v_sum <> v_c.total THEN
        RAISE EXCEPTION 'milestones sum to %, total is %', v_sum, v_c.total USING ERRCODE = 'P2004';
    END IF;

    SELECT m.debit_ledger_id INTO v_ledger FROM wallet.contract_move(
        wallet.contract_user_account(v_c.poster_id), wallet.contract_escrow_account_id(),
        v_c.currency, v_c.total + v_c.arbiter_fee, 'contract_escrow'::wallet.source_kind,
        'contract escrow', 'contract', v_c.ref_no,
        wallet.contract_key('escrow:' || v_c.id || ':' || p_idempotency_key)) m;

    UPDATE wallet.contract
       SET status = 'active', activated_at = v_now, activation_key = p_idempotency_key,
           escrow_ledger_id = v_ledger, updated_at = v_now
     WHERE id = v_c.id;
    PERFORM wallet.contract_log(v_c.id, 'activated', p_actor_id, v_role, v_c.terms_version, NULL, NULL, v_ledger);
    RETURN 'active'::wallet.contract_status;
END;
$$;

CREATE OR REPLACE FUNCTION wallet.service_contract_submit(
    p_actor_id    UUID,
    p_contract_id UUID,
    p_seq         INTEGER,
    p_note        TEXT
)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c wallet.contract%ROWTYPE := wallet.contract_lock(p_contract_id);
BEGIN
    IF p_actor_id IS DISTINCT FROM v_c.taker_id THEN
        RAISE EXCEPTION 'only the taker submits a milestone' USING ERRCODE = 'P2003';
    END IF;
    IF v_c.status <> 'active' THEN
        RAISE EXCEPTION 'contract is %; cannot submit', v_c.status USING ERRCODE = 'P2002';
    END IF;
    IF p_note IS NOT NULL AND char_length(p_note) > 2000 THEN
        RAISE EXCEPTION 'note exceeds 2000 characters' USING ERRCODE = '22001';
    END IF;
    UPDATE wallet.contract_milestone
       SET status = 'submitted', submitted_at = statement_timestamp()
     WHERE contract_id = v_c.id AND seq = p_seq AND status = 'open';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'milestone % is not open', p_seq USING ERRCODE = 'P2007';
    END IF;
    UPDATE wallet.contract SET updated_at = statement_timestamp() WHERE id = v_c.id;
    PERFORM wallet.contract_log(v_c.id, 'milestone_submitted', p_actor_id, 'taker',
        v_c.terms_version, p_seq, NULLIF(btrim(p_note), ''), NULL);
END;
$$;

-- The poster releases a submitted milestone to the taker, less the marketplace
-- fee, while active or disputed: paying the taker needs no arbiter.
CREATE OR REPLACE FUNCTION wallet.service_contract_release(
    p_actor_id        UUID,
    p_contract_id     UUID,
    p_seq             INTEGER,
    p_idempotency_key UUID
)
RETURNS wallet.contract_milestone_status
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c  wallet.contract%ROWTYPE := wallet.contract_lock(p_contract_id);
    v_ms wallet.contract_milestone%ROWTYPE;
BEGIN
    IF p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'idempotency_key is required' USING ERRCODE = '22004';
    END IF;
    IF p_actor_id IS DISTINCT FROM v_c.poster_id THEN
        RAISE EXCEPTION 'only the poster releases a milestone' USING ERRCODE = 'P2003';
    END IF;
    SELECT * INTO v_ms FROM wallet.contract_milestone WHERE contract_id = v_c.id AND seq = p_seq;
    IF v_ms.id IS NULL THEN
        RAISE EXCEPTION 'milestone % not found', p_seq USING ERRCODE = 'P2001';
    END IF;
    IF v_ms.settle_key = p_idempotency_key THEN
        IF EXISTS (SELECT 1 FROM wallet.contract_event
                    WHERE contract_id = v_c.id AND milestone_seq = p_seq AND kind = 'milestone_released') THEN
            RETURN v_ms.status;
        END IF;
        RAISE EXCEPTION 'milestone % was decided, not released', p_seq USING ERRCODE = 'P2007';
    END IF;
    IF v_c.status NOT IN ('active', 'disputed') THEN
        RAISE EXCEPTION 'contract is %; cannot release', v_c.status USING ERRCODE = 'P2002';
    END IF;
    IF v_ms.status <> 'submitted' THEN
        RAISE EXCEPTION 'milestone % is %, not submitted', p_seq, v_ms.status USING ERRCODE = 'P2007';
    END IF;

    PERFORM wallet.contract_lock_accounts(v_c);
    v_ms := wallet.contract_settle_milestone(v_c, p_seq, v_ms.amount, p_idempotency_key);
    UPDATE wallet.contract SET updated_at = statement_timestamp() WHERE id = v_c.id;
    PERFORM wallet.contract_log(v_c.id, 'milestone_released', p_actor_id, 'poster',
        v_c.terms_version, p_seq, NULL, v_ms.released_ledger_id);
    PERFORM wallet.contract_complete_if_done(v_c.id, p_actor_id, 'poster');
    RETURN v_ms.status;
END;
$$;

-- Poster or taker, while active. A revoked arbiter sends it straight to staff.
CREATE OR REPLACE FUNCTION wallet.service_contract_dispute(
    p_actor_id    UUID,
    p_contract_id UUID,
    p_reason      TEXT
)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c      wallet.contract%ROWTYPE := wallet.contract_lock(p_contract_id);
    v_role   wallet.contract_role := wallet.contract_role_of(v_c, p_actor_id);
    v_reason TEXT := NULLIF(btrim(p_reason), '');
    v_now    TIMESTAMPTZ := statement_timestamp();
    v_eligible BOOLEAN;
BEGIN
    IF v_role IS NULL OR v_role NOT IN ('poster', 'taker') THEN
        RAISE EXCEPTION 'only the poster or taker opens a dispute' USING ERRCODE = 'P2003';
    END IF;
    IF v_c.status <> 'active' THEN
        RAISE EXCEPTION 'contract is %; cannot dispute', v_c.status USING ERRCODE = 'P2002';
    END IF;
    IF v_reason IS NULL OR char_length(v_reason) > 2000 THEN
        RAISE EXCEPTION 'reason must be 1 to 2000 characters' USING ERRCODE = '22023';
    END IF;
    SELECT revoked_at IS NULL INTO v_eligible FROM wallet.arbiter WHERE user_id = v_c.arbiter_id FOR SHARE;
    UPDATE wallet.contract
       SET status = 'disputed', dispute_opened_at = v_now,
           dispute_deadline = v_now + interval '7 days', updated_at = v_now
     WHERE id = v_c.id
     RETURNING * INTO v_c;
    PERFORM wallet.contract_log(v_c.id, 'dispute_opened', p_actor_id, v_role, v_c.terms_version, NULL, v_reason, NULL);
    IF NOT COALESCE(v_eligible, FALSE) THEN
        PERFORM wallet.contract_escalate(v_c, NULL, NULL, 'arbiter no longer eligible');
    END IF;
END;
$$;

-- The arbiter while disputed and not escalated, or staff (USER_MANAGE) once
-- escalated, past dispute_deadline, or the arbiter is revoked. An arbiter's first decision pays their fee.
CREATE OR REPLACE FUNCTION wallet.service_contract_decide(
    p_actor_id        UUID,
    p_contract_id     UUID,
    p_seq             INTEGER,
    p_to_taker        BIGINT,
    p_reason          TEXT,
    p_idempotency_key UUID
)
RETURNS wallet.contract_milestone_status
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c      wallet.contract%ROWTYPE := wallet.contract_lock(p_contract_id);
    v_ms     wallet.contract_milestone%ROWTYPE;
    v_role   wallet.contract_role;
    v_reason TEXT := NULLIF(btrim(p_reason), '');
    v_due    BOOLEAN;
BEGIN
    IF p_actor_id IS NULL OR p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'actor_id and idempotency_key are required' USING ERRCODE = '22004';
    END IF;
    SELECT * INTO v_ms FROM wallet.contract_milestone WHERE contract_id = v_c.id AND seq = p_seq;
    IF v_ms.id IS NULL THEN
        RAISE EXCEPTION 'milestone % not found', p_seq USING ERRCODE = 'P2001';
    END IF;
    IF v_ms.settle_key = p_idempotency_key THEN
        IF EXISTS (SELECT 1 FROM wallet.contract_event
                    WHERE contract_id = v_c.id AND milestone_seq = p_seq
                      AND kind = 'milestone_decided' AND actor_id = p_actor_id
                      AND (actor_role = 'staff' AND wallet.contract_staff_can(p_actor_id, x'00000800'::int)
                           OR actor_role = 'arbiter' AND p_actor_id = v_c.arbiter_id
                              AND wallet.contract_arbiter_eligible(p_actor_id))) THEN
            IF v_ms.to_taker IS DISTINCT FROM p_to_taker THEN
                RAISE EXCEPTION 'idempotency_key % replay mismatch: milestone % settled with to_taker %',
                    p_idempotency_key, p_seq, v_ms.to_taker USING ERRCODE = '40001';
            END IF;
            RETURN v_ms.status;
        END IF;
        RAISE EXCEPTION 'caller cannot decide this dispute' USING ERRCODE = 'P2003';
    END IF;
    IF v_c.status <> 'disputed' THEN
        RAISE EXCEPTION 'contract is %; only a dispute is decided', v_c.status USING ERRCODE = 'P2002';
    END IF;
    IF v_reason IS NULL OR char_length(v_reason) > 2000 THEN
        RAISE EXCEPTION 'reason must be 1 to 2000 characters' USING ERRCODE = '22023';
    END IF;

    v_due := v_c.escalated_at IS NOT NULL OR v_c.dispute_deadline <= statement_timestamp()
             OR NOT wallet.contract_arbiter_eligible(v_c.arbiter_id);
    IF NOT v_due AND p_actor_id = v_c.arbiter_id AND wallet.contract_arbiter_eligible(p_actor_id) THEN
        v_role := 'arbiter';
    ELSIF v_due AND p_actor_id NOT IN (v_c.poster_id, v_c.taker_id, v_c.arbiter_id)
          AND wallet.contract_staff_can(p_actor_id, x'00000800'::int) THEN
        v_role := 'staff';
        PERFORM wallet.contract_escalate(v_c, NULL, NULL, 'dispute_deadline passed or arbiter revoked');
    ELSE
        RAISE EXCEPTION 'caller cannot decide this dispute' USING ERRCODE = 'P2003';
    END IF;

    PERFORM wallet.contract_lock_accounts(v_c);
    v_ms := wallet.contract_settle_milestone(v_c, p_seq, p_to_taker, p_idempotency_key);
    IF v_role = 'arbiter' THEN
        PERFORM wallet.contract_settle_fee(v_c, TRUE);
    END IF;
    UPDATE wallet.contract SET updated_at = statement_timestamp() WHERE id = v_c.id;
    PERFORM wallet.contract_log(v_c.id, 'milestone_decided', p_actor_id, v_role,
        v_c.terms_version, p_seq, v_reason, COALESCE(v_ms.released_ledger_id, v_ms.refund_ledger_id));
    PERFORM wallet.contract_complete_if_done(v_c.id, p_actor_id, v_role);
    RETURN v_ms.status;
END;
$$;

-- The arbiter. While proposed it withdraws them (terms_version bumps and
-- every acceptance clears); while disputed it escalates to staff.
CREATE OR REPLACE FUNCTION wallet.service_contract_decline(
    p_actor_id    UUID,
    p_contract_id UUID,
    p_reason      TEXT
)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c      wallet.contract%ROWTYPE := wallet.contract_lock(p_contract_id);
    v_reason TEXT := NULLIF(btrim(p_reason), '');
    v_now    TIMESTAMPTZ := statement_timestamp();
BEGIN
    IF p_actor_id IS NULL OR p_actor_id IS DISTINCT FROM v_c.arbiter_id THEN
        RAISE EXCEPTION 'only the arbiter declines' USING ERRCODE = 'P2003';
    END IF;
    IF v_reason IS NOT NULL AND char_length(v_reason) > 2000 THEN
        RAISE EXCEPTION 'reason exceeds 2000 characters' USING ERRCODE = '22001';
    END IF;
    IF v_c.status = 'proposed' THEN
        UPDATE wallet.contract
           SET arbiter_id = NULL, terms_version = terms_version + 1,
               poster_accepted_at = NULL, taker_accepted_at = NULL, arbiter_accepted_at = NULL,
               updated_at = v_now
         WHERE id = v_c.id;
        PERFORM wallet.contract_log(v_c.id, 'arbiter_declined', p_actor_id, 'arbiter',
            v_c.terms_version + 1, NULL, v_reason, NULL);
    ELSIF v_c.status = 'disputed' AND v_c.escalated_at IS NULL THEN
        PERFORM wallet.contract_log(v_c.id, 'arbiter_declined', p_actor_id, 'arbiter',
            v_c.terms_version, NULL, v_reason, NULL);
        PERFORM wallet.contract_escalate(v_c, p_actor_id, 'arbiter', v_reason);
    ELSE
        RAISE EXCEPTION 'contract is %; nothing to decline', v_c.status USING ERRCODE = 'P2002';
    END IF;
END;
$$;

-- While proposed the poster or taker cancels outright. While active both must
-- ask; the second request refunds every unsettled milestone and the held fee.
CREATE OR REPLACE FUNCTION wallet.service_contract_cancel(
    p_actor_id    UUID,
    p_contract_id UUID,
    p_reason      TEXT
)
RETURNS wallet.contract_status
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c      wallet.contract%ROWTYPE := wallet.contract_lock(p_contract_id);
    v_role   wallet.contract_role := wallet.contract_role_of(v_c, p_actor_id);
    v_reason TEXT := NULLIF(btrim(p_reason), '');
    v_now    TIMESTAMPTZ := statement_timestamp();
    v_refund BIGINT;
    v_ledger BIGINT;
BEGIN
    IF v_role IS NULL OR v_role NOT IN ('poster', 'taker') THEN
        RAISE EXCEPTION 'only the poster or taker cancels' USING ERRCODE = 'P2003';
    END IF;
    IF v_reason IS NOT NULL AND char_length(v_reason) > 2000 THEN
        RAISE EXCEPTION 'reason exceeds 2000 characters' USING ERRCODE = '22001';
    END IF;

    IF v_c.status = 'proposed' THEN
        UPDATE wallet.contract
           SET status = 'cancelled', closed_at = v_now, updated_at = v_now
         WHERE id = v_c.id;
        PERFORM wallet.contract_log(v_c.id, 'cancelled', p_actor_id, v_role, v_c.terms_version, NULL, v_reason, NULL);
        RETURN 'cancelled'::wallet.contract_status;
    END IF;
    IF v_c.status <> 'active' THEN
        RAISE EXCEPTION 'contract is %; cannot cancel', v_c.status USING ERRCODE = 'P2002';
    END IF;

    IF (v_role = 'poster' AND v_c.poster_cancel_requested_at IS NULL)
       OR (v_role = 'taker' AND v_c.taker_cancel_requested_at IS NULL) THEN
        UPDATE wallet.contract
           SET poster_cancel_requested_at = CASE WHEN v_role = 'poster' THEN v_now ELSE poster_cancel_requested_at END,
               taker_cancel_requested_at  = CASE WHEN v_role = 'taker'  THEN v_now ELSE taker_cancel_requested_at END,
               updated_at = v_now
         WHERE id = v_c.id
         RETURNING * INTO v_c;
        PERFORM wallet.contract_log(v_c.id, 'cancel_requested', p_actor_id, v_role, v_c.terms_version, NULL, v_reason, NULL);
    END IF;
    IF v_c.poster_cancel_requested_at IS NULL OR v_c.taker_cancel_requested_at IS NULL THEN
        RETURN v_c.status;
    END IF;

    PERFORM wallet.contract_lock_accounts(v_c);
    SELECT COALESCE(SUM(amount), 0) INTO v_refund
      FROM wallet.contract_milestone
     WHERE contract_id = v_c.id AND status IN ('open', 'submitted');
    IF v_c.fee_settled_at IS NULL THEN
        v_refund := v_refund + v_c.arbiter_fee;
    END IF;
    IF v_refund > 0 THEN
        SELECT m.credit_ledger_id INTO v_ledger FROM wallet.contract_move(
            wallet.contract_escrow_account_id(), wallet.contract_user_account(v_c.poster_id),
            v_c.currency, v_refund, 'contract_refund'::wallet.source_kind,
            'contract cancelled', 'contract', v_c.ref_no,
            wallet.contract_key('cancel:' || v_c.id)) m;
    END IF;

    UPDATE wallet.contract_milestone
       SET status = 'refunded', settled_at = v_now, to_taker = 0, to_poster = amount,
           refund_ledger_id = v_ledger
     WHERE contract_id = v_c.id AND status IN ('open', 'submitted');
    UPDATE wallet.contract
       SET status = 'cancelled', closed_at = v_now, updated_at = v_now,
           fee_settled_at = COALESCE(fee_settled_at, v_now),
           fee_paid = COALESCE(fee_paid, FALSE),
           fee_ledger_id = CASE WHEN fee_settled_at IS NULL AND arbiter_fee > 0 THEN v_ledger ELSE fee_ledger_id END
     WHERE id = v_c.id;
    PERFORM wallet.contract_log(v_c.id, 'cancelled', p_actor_id, v_role, v_c.terms_version, NULL, v_reason, v_ledger);
    RETURN 'cancelled'::wallet.contract_status;
END;
$$;

-- Escalates disputes past dispute_deadline to staff. For pg_cron.
CREATE OR REPLACE FUNCTION wallet.service_contract_expire_disputes(p_limit INTEGER DEFAULT 100)
RETURNS INTEGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c     wallet.contract%ROWTYPE;
    v_count INTEGER := 0;
BEGIN
    FOR v_c IN
        SELECT * FROM wallet.contract
         WHERE status = 'disputed' AND escalated_at IS NULL
           AND dispute_deadline <= statement_timestamp()
         ORDER BY dispute_deadline
         LIMIT LEAST(GREATEST(COALESCE(p_limit, 100), 1), 1000)
         FOR UPDATE SKIP LOCKED
    LOOP
        PERFORM wallet.contract_escalate(v_c, NULL, NULL, 'dispute_deadline passed');
        v_count := v_count + 1;
    END LOOP;
    RETURN v_count;
END;
$$;

-- Contracts the user is a party to or arbitrates, newest first.
CREATE OR REPLACE FUNCTION wallet.service_contract_list_mine(
    p_user_id           UUID,
    p_role              wallet.contract_role DEFAULT NULL,
    p_status            wallet.contract_status DEFAULT NULL,
    p_limit             INTEGER DEFAULT 25,
    p_before_created_at TIMESTAMPTZ DEFAULT NULL,
    p_before_id         UUID DEFAULT NULL
)
RETURNS SETOF JSONB
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_limit INTEGER := LEAST(GREATEST(COALESCE(p_limit, 25), 1), 100);
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id is required' USING ERRCODE = '22004';
    END IF;
    IF (p_before_created_at IS NULL) <> (p_before_id IS NULL) THEN
        RAISE EXCEPTION 'cursor requires both before_created_at and before_id' USING ERRCODE = '22023';
    END IF;
    IF p_role = 'staff' THEN
        RAISE EXCEPTION 'role must be poster, taker or arbiter' USING ERRCODE = '22023';
    END IF;
    RETURN QUERY
    SELECT wallet.contract_json(c.id)
      FROM wallet.contract c
     WHERE CASE p_role
               WHEN 'poster'  THEN c.poster_id = p_user_id
               WHEN 'taker'   THEN c.taker_id = p_user_id
               WHEN 'arbiter' THEN c.arbiter_id = p_user_id
               ELSE p_user_id IN (c.poster_id, c.taker_id, c.arbiter_id)
           END
       AND (p_status IS NULL OR c.status = p_status)
       AND (
           p_before_created_at IS NULL
           OR c.created_at < p_before_created_at
           OR (c.created_at = p_before_created_at AND c.id < p_before_id)
       )
     ORDER BY c.created_at DESC, c.id DESC
     LIMIT v_limit;
END;
$$;

-- A party, the arbiter, or staff with USER_VIEW (0x400) or USER_MANAGE.
CREATE OR REPLACE FUNCTION wallet.service_contract_detail(p_user_id UUID, p_contract_id UUID)
RETURNS JSONB
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_c wallet.contract%ROWTYPE;
BEGIN
    IF p_user_id IS NULL OR p_contract_id IS NULL THEN
        RAISE EXCEPTION 'user_id and contract_id are required' USING ERRCODE = '22004';
    END IF;
    SELECT * INTO v_c FROM wallet.contract WHERE id = p_contract_id;
    IF v_c.id IS NULL
       OR (wallet.contract_role_of(v_c, p_user_id) IS NULL
           AND NOT wallet.contract_staff_can(p_user_id, x'00000c00'::int)) THEN
        RAISE EXCEPTION 'contract % not found', p_contract_id USING ERRCODE = 'P2001';
    END IF;
    RETURN jsonb_build_object(
        'contract', wallet.contract_json(v_c.id),
        'events', COALESCE((
            SELECT jsonb_agg(jsonb_build_object(
                'event_id', e.id,
                'kind', e.kind,
                'actor_id', e.actor_id,
                'actor_role', e.actor_role,
                'terms_version', e.terms_version,
                'milestone_seq', e.milestone_seq,
                'reason', e.reason,
                'ledger_id', e.ledger_id,
                'at', e.at
            ) ORDER BY e.id)
              FROM wallet.contract_event e
             WHERE e.contract_id = v_c.id
        ), '[]'::jsonb)
    );
END;
$$;

-- ============================================================================
-- PUBLIC PROXIES — caller from the JWT; the only contract functions
-- authenticated may execute
-- ============================================================================

CREATE OR REPLACE FUNCTION private.proxy_contract_caller()
RETURNS UUID
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_user_id UUID := auth.uid();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'not_authenticated' USING ERRCODE = '28000';
    END IF;
    RETURN v_user_id;
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_propose(
    p_as_role         TEXT,
    p_counterparty_id UUID,
    p_arbiter_id      UUID,
    p_currency        TEXT,
    p_milestones      JSONB,
    p_arbiter_fee     BIGINT,
    p_deadline        TIMESTAMPTZ,
    p_gig_id          UUID,
    p_application_id  UUID,
    p_idempotency_key UUID
)
RETURNS UUID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    RETURN wallet.service_contract_propose(
        private.proxy_contract_caller(), p_as_role::wallet.contract_role, p_counterparty_id,
        p_arbiter_id, COALESCE(p_currency, 'credits')::wallet.currency_kind, p_milestones,
        p_arbiter_fee, p_deadline, p_gig_id, p_application_id, p_idempotency_key);
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_change_terms(
    p_contract_id   UUID,
    p_terms_version INTEGER,
    p_arbiter_id    UUID,
    p_milestones    JSONB,
    p_arbiter_fee   BIGINT,
    p_deadline      TIMESTAMPTZ
)
RETURNS INTEGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    RETURN wallet.service_contract_change_terms(
        private.proxy_contract_caller(), p_contract_id, p_terms_version,
        p_arbiter_id, p_milestones, p_arbiter_fee, p_deadline);
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_accept(p_contract_id UUID, p_terms_version INTEGER, p_idempotency_key UUID)
RETURNS TEXT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    RETURN wallet.service_contract_accept(
        private.proxy_contract_caller(), p_contract_id, p_terms_version, p_idempotency_key)::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_submit(p_contract_id UUID, p_seq INTEGER, p_note TEXT)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    PERFORM wallet.service_contract_submit(private.proxy_contract_caller(), p_contract_id, p_seq, p_note);
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_release(p_contract_id UUID, p_seq INTEGER, p_idempotency_key UUID)
RETURNS TEXT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    RETURN wallet.service_contract_release(
        private.proxy_contract_caller(), p_contract_id, p_seq, p_idempotency_key)::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_dispute(p_contract_id UUID, p_reason TEXT)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    PERFORM wallet.service_contract_dispute(private.proxy_contract_caller(), p_contract_id, p_reason);
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_decide(
    p_contract_id     UUID,
    p_seq             INTEGER,
    p_to_taker        BIGINT,
    p_reason          TEXT,
    p_idempotency_key UUID
)
RETURNS TEXT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    RETURN wallet.service_contract_decide(
        private.proxy_contract_caller(), p_contract_id, p_seq, p_to_taker, p_reason, p_idempotency_key)::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_decline(p_contract_id UUID, p_reason TEXT)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    PERFORM wallet.service_contract_decline(private.proxy_contract_caller(), p_contract_id, p_reason);
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_cancel(p_contract_id UUID, p_reason TEXT)
RETURNS TEXT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    RETURN wallet.service_contract_cancel(private.proxy_contract_caller(), p_contract_id, p_reason)::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_list_mine(
    p_role              TEXT DEFAULT NULL,
    p_status            TEXT DEFAULT NULL,
    p_limit             INTEGER DEFAULT 25,
    p_before_created_at TIMESTAMPTZ DEFAULT NULL,
    p_before_id         UUID DEFAULT NULL
)
RETURNS SETOF JSONB
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    RETURN QUERY SELECT * FROM wallet.service_contract_list_mine(
        private.proxy_contract_caller(), p_role::wallet.contract_role, p_status::wallet.contract_status,
        p_limit, p_before_created_at, p_before_id);
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_detail(p_contract_id UUID)
RETURNS JSONB
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    RETURN wallet.service_contract_detail(private.proxy_contract_caller(), p_contract_id);
END;
$$;

CREATE OR REPLACE FUNCTION public.proxy_contract_expire_disputes(p_limit INTEGER DEFAULT 100)
RETURNS INTEGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    IF NOT wallet.contract_staff_can(private.proxy_contract_caller(), x'00000800'::int) THEN
        RAISE EXCEPTION 'staff permission required' USING ERRCODE = 'P2003';
    END IF;
    RETURN wallet.service_contract_expire_disputes(p_limit);
END;
$$;

-- ============================================================================
-- OWNERSHIP AND GRANTS
-- ============================================================================

DO $grants$
DECLARE
    fn REGPROCEDURE;
BEGIN
    FOR fn IN
        SELECT p.oid::REGPROCEDURE
          FROM pg_catalog.pg_proc p
          JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
         WHERE (n.nspname = 'wallet' AND (p.proname LIKE 'contract\_%' OR p.proname LIKE 'service\_contract\_%'
                OR p.proname IN ('service_grant_arbiter', 'service_revoke_arbiter', 'trg_contract_event_immutable')))
            OR (n.nspname = 'private' AND p.proname = 'proxy_contract_caller')
            OR (n.nspname = 'public' AND p.proname LIKE 'proxy\_contract\_%')
    LOOP
        EXECUTE format('ALTER FUNCTION %s OWNER TO service_role', fn);
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', fn);
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO service_role', fn);
    END LOOP;
END
$grants$;

GRANT EXECUTE ON FUNCTION public.proxy_contract_propose(TEXT, UUID, UUID, TEXT, JSONB, BIGINT, TIMESTAMPTZ, UUID, UUID, UUID) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_change_terms(UUID, INTEGER, UUID, JSONB, BIGINT, TIMESTAMPTZ) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_accept(UUID, INTEGER, UUID) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_submit(UUID, INTEGER, TEXT) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_release(UUID, INTEGER, UUID) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_dispute(UUID, TEXT) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_decide(UUID, INTEGER, BIGINT, TEXT, UUID) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_decline(UUID, TEXT) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_cancel(UUID, TEXT) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_list_mine(TEXT, TEXT, INTEGER, TIMESTAMPTZ, UUID) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_detail(UUID) TO authenticated;
GRANT EXECUTE ON FUNCTION public.proxy_contract_expire_disputes(INTEGER) TO authenticated;
GRANT EXECUTE ON FUNCTION wallet.service_contract_expire_disputes(INTEGER) TO postgres;

-- Run by the down migration before it drops anything: the table lock holds
-- activation off while Contract Escrow is read.
CREATE OR REPLACE FUNCTION wallet.contract_drop_guard()
RETURNS VOID
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
    LOCK TABLE wallet.contract, wallet.arbiter IN ACCESS EXCLUSIVE MODE;
    IF (EXISTS (SELECT 1 FROM wallet.contract) OR EXISTS (SELECT 1 FROM wallet.arbiter))
       AND current_setting('app.allow_marketplace_unsafe_down', true) IS DISTINCT FROM 'on' THEN
        RAISE EXCEPTION 'wallet.contract or wallet.arbiter has rows; set app.allow_marketplace_unsafe_down=on to drop them';
    END IF;
    IF EXISTS (SELECT 1 FROM wallet.balance
                WHERE account_id = '00000000-0000-0000-0000-000000000003'
                  AND (credits <> 0 OR khash <> 0)) THEN
        RAISE EXCEPTION 'Contract Escrow still holds money; settle every contract first';
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION wallet.contract_drop_guard() FROM PUBLIC, anon, authenticated, service_role;

-- migrate:down

-- Contracts hold money: dropping them is refused while Contract Escrow holds
-- any, and otherwise unless the session opts in.
-- The source_kind values stay (Postgres has no DROP VALUE), and so do Contract
-- Escrow and its audit row once any ledger row names the account.
SELECT wallet.contract_drop_guard();

DO $drop$
DECLARE
    fn REGPROCEDURE;
BEGIN
    FOR fn IN
        SELECT p.oid::REGPROCEDURE
          FROM pg_catalog.pg_proc p
          JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
         WHERE (n.nspname = 'wallet' AND (p.proname LIKE 'contract\_%' OR p.proname LIKE 'service\_contract\_%'
                OR p.proname IN ('service_grant_arbiter', 'service_revoke_arbiter')))
            OR (n.nspname = 'private' AND p.proname = 'proxy_contract_caller')
            OR (n.nspname = 'public' AND p.proname LIKE 'proxy\_contract\_%')
    LOOP
        EXECUTE format('DROP FUNCTION %s', fn);
    END LOOP;
END
$drop$;

DROP FUNCTION IF EXISTS wallet.jobboard_contract_link_check(UUID, UUID, UUID, UUID);
DROP TABLE wallet.contract_event;
DROP FUNCTION wallet.trg_contract_event_immutable();
DROP TABLE wallet.contract_milestone;
DROP TABLE wallet.contract;
DROP TABLE wallet.arbiter;

DROP TYPE wallet.contract_event_kind;
DROP TYPE wallet.contract_role;
DROP TYPE wallet.contract_milestone_status;
DROP TYPE wallet.contract_status;

DELETE FROM wallet.balance
 WHERE account_id = '00000000-0000-0000-0000-000000000003'
   AND NOT EXISTS (SELECT 1 FROM wallet.ledger WHERE account_id = '00000000-0000-0000-0000-000000000003');
DELETE FROM wallet.account
 WHERE id = '00000000-0000-0000-0000-000000000003'
   AND NOT EXISTS (SELECT 1 FROM wallet.ledger WHERE account_id = '00000000-0000-0000-0000-000000000003');

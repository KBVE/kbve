-- Contracts: three-party acceptance, Contract Escrow, milestones, disputes,
-- arbiter grants and the proxies' grants.

-- SEED
INSERT INTO auth.users (id) VALUES
    ('c0350000-0000-4000-8000-000000000001'),  -- poster
    ('c0350000-0000-4000-8000-000000000002'),  -- taker
    ('c0350000-0000-4000-8000-000000000003'),  -- arbiter
    ('c0350000-0000-4000-8000-000000000004'),  -- arbiter, revoked
    ('c0350000-0000-4000-8000-000000000005'),  -- staff, USER_MANAGE
    ('c0350000-0000-4000-8000-000000000006'),  -- nobody
    ('c0350000-0000-4000-8000-000000000007')   -- poster with no money
ON CONFLICT DO NOTHING;

INSERT INTO staff.members (user_id, permissions) VALUES
    ('c0350000-0000-4000-8000-000000000005', x'00000800'::int)
ON CONFLICT (user_id) DO UPDATE SET permissions = EXCLUDED.permissions;

-- Ledger refs left by an earlier apply of this migration.
SELECT wallet.service_credit(a.id, 'credits', 1, 'admin', 'earlier contract', ref_type, ref_id, key)
  FROM wallet.account a,
       (VALUES ('contract', 900::BIGINT, 'c0350000-0000-4000-8000-0000000000a1'::UUID),
               ('contract_milestone', 950::BIGINT, 'c0350000-0000-4000-8000-0000000000a2'::UUID)) AS r(ref_type, ref_id, key)
 WHERE a.kind = 'user' AND a.user_id = 'c0350000-0000-4000-8000-000000000006';

-- ASSERT_AFTER_UP

CREATE FUNCTION pg_temp.expect_fail(p_sql TEXT, p_state TEXT, p_what TEXT)
RETURNS VOID LANGUAGE plpgsql AS $$
BEGIN
    BEGIN
        EXECUTE p_sql;
    EXCEPTION WHEN OTHERS THEN
        IF p_state IS NOT NULL AND SQLSTATE <> p_state THEN
            RAISE EXCEPTION 'fail: % raised % (%), expected %', p_what, SQLSTATE, SQLERRM, p_state;
        END IF;
        RETURN;
    END;
    RAISE EXCEPTION 'fail: % did not raise', p_what;
END;
$$;

CREATE FUNCTION pg_temp.bal(p_user UUID, p_currency TEXT DEFAULT 'credits')
RETURNS BIGINT LANGUAGE sql AS $$
    SELECT CASE p_currency WHEN 'credits' THEN b.credits ELSE b.khash END
      FROM wallet.balance b
      JOIN wallet.account a ON a.id = b.account_id
     WHERE a.kind = 'user' AND a.user_id = p_user;
$$;

CREATE FUNCTION pg_temp.escrow(p_currency TEXT DEFAULT 'credits')
RETURNS BIGINT LANGUAGE sql AS $$
    SELECT CASE p_currency WHEN 'credits' THEN credits ELSE khash END
      FROM wallet.balance WHERE account_id = '00000000-0000-0000-0000-000000000003';
$$;

CREATE FUNCTION pg_temp.check_invariant(p_where TEXT)
RETURNS VOID LANGUAGE plpgsql AS $$
DECLARE
    r RECORD;
BEGIN
    FOR r IN SELECT * FROM wallet.service_contract_escrow_check() LOOP
        IF r.balance <> r.held THEN
            RAISE EXCEPTION 'fail: % escrow % balance % <> held %', p_where, r.currency, r.balance, r.held;
        END IF;
    END LOOP;
END;
$$;

CREATE FUNCTION pg_temp.propose(p_arbiter UUID, p_fee BIGINT, p_currency TEXT DEFAULT 'credits',
                                p_poster UUID DEFAULT 'c0350000-0000-4000-8000-000000000001')
RETURNS UUID LANGUAGE sql AS $$
    SELECT wallet.service_contract_propose(
        p_poster, 'poster', 'c0350000-0000-4000-8000-000000000002', p_arbiter,
        p_currency::wallet.currency_kind,
        '[{"title":"design","amount":300},{"title":"build","amount":700}]'::jsonb,
        p_fee, NULL, NULL, NULL, gen_random_uuid());
$$;

CREATE FUNCTION pg_temp.activate(p_id UUID)
RETURNS VOID LANGUAGE plpgsql AS $$
DECLARE
    v INTEGER;
BEGIN
    SELECT terms_version INTO v FROM wallet.contract WHERE id = p_id;
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', p_id, v, gen_random_uuid());
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000003', p_id, v, gen_random_uuid());
    IF (SELECT status FROM wallet.contract WHERE id = p_id) <> 'active' THEN
        RAISE EXCEPTION 'fail: contract % did not activate', p_id;
    END IF;
END;
$$;

GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA pg_temp TO service_role, authenticated;

-- Grants: anon gets nothing, authenticated only proxy_contract_*.
DO $$
DECLARE
    v_bad TEXT;
BEGIN
    SELECT string_agg(p.oid::regprocedure::TEXT, ', ') INTO v_bad
      FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
     WHERE ((n.nspname = 'wallet' AND (p.proname LIKE 'contract\_%' OR p.proname LIKE 'service\_contract\_%'
             OR p.proname IN ('service_grant_arbiter', 'service_revoke_arbiter', 'trg_contract_event_immutable')))
            OR (n.nspname = 'wallet' AND p.proname = 'jobboard_contract_link_check')
            OR (n.nspname = 'private' AND p.proname = 'proxy_contract_caller')
            OR (n.nspname = 'public' AND p.proname LIKE 'proxy\_contract\_%'))
       AND (has_function_privilege('anon', p.oid, 'EXECUTE')
            OR (has_function_privilege('authenticated', p.oid, 'EXECUTE')
                AND NOT (n.nspname = 'public' AND p.proname LIKE 'proxy\_contract\_%')));
    IF v_bad IS NOT NULL THEN
        RAISE EXCEPTION 'fail: functions open to anon or authenticated: %', v_bad;
    END IF;
    IF (SELECT count(*) FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'public' AND p.proname LIKE 'proxy\_contract\_%'
           AND has_function_privilege('authenticated', p.oid, 'EXECUTE')) <> 12 THEN
        RAISE EXCEPTION 'fail: expected 12 proxy_contract_* granted to authenticated';
    END IF;
    IF has_table_privilege('authenticated', 'wallet.contract', 'SELECT')
       OR has_table_privilege('anon', 'wallet.contract_event', 'SELECT') THEN
        RAISE EXCEPTION 'fail: contract tables readable by clients';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM wallet.account
                    WHERE id = '00000000-0000-0000-0000-000000000003' AND kind = 'escrow'
                      AND label = 'Contract Escrow')
       OR wallet.contract_escrow_account_id() <> '00000000-0000-0000-0000-000000000003' THEN
        RAISE EXCEPTION 'fail: Contract Escrow account missing';
    END IF;
END;
$$;

SET ROLE service_role;

-- Arbiter grants: staff with USER_MANAGE only, never themselves.
DO $$
BEGIN
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_grant_arbiter(
        'c0350000-0000-4000-8000-000000000006', 'c0350000-0000-4000-8000-000000000003')$q$,
        NULL, 'grant by non-staff');
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_grant_arbiter(
        NULL, 'c0350000-0000-4000-8000-000000000003')$q$, '22004', 'grant without actor');
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_grant_arbiter(
        'c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000005')$q$,
        'P2003', 'self grant');

    PERFORM wallet.service_grant_arbiter('c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000003');
    PERFORM wallet.service_grant_arbiter('c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000004');
    PERFORM wallet.service_revoke_arbiter('c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000004', 'test');
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_revoke_arbiter(
        'c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000004')$q$,
        'P2006', 'revoke twice');
    IF NOT wallet.contract_arbiter_eligible('c0350000-0000-4000-8000-000000000003')
       OR wallet.contract_arbiter_eligible('c0350000-0000-4000-8000-000000000004') THEN
        RAISE EXCEPTION 'fail: arbiter eligibility wrong after grant/revoke';
    END IF;

    PERFORM wallet.service_credit(wallet.contract_user_account('c0350000-0000-4000-8000-000000000001'),
        'credits', 1000000, 'admin', 'contract test', NULL, NULL, gen_random_uuid());
    PERFORM wallet.service_credit(wallet.contract_user_account('c0350000-0000-4000-8000-000000000001'),
        'khash', 5000, 'admin', 'contract test', NULL, NULL, gen_random_uuid());
END;
$$;

-- Propose: three different users, an eligible arbiter, fee at most 10%.
DO $$
DECLARE
    v_key UUID := gen_random_uuid();
    v_id  UUID;
BEGIN
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000001',
        'c0350000-0000-4000-8000-000000000003', NULL, '[{"title":"a","amount":10}]', 0,
        NULL, NULL, NULL, gen_random_uuid())$q$, 'P2004', 'poster = taker');
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000002', NULL, '[{"title":"a","amount":10}]', 0,
        NULL, NULL, NULL, gen_random_uuid())$q$, 'P2004', 'arbiter = taker');
    PERFORM pg_temp.expect_fail($q$SELECT pg_temp.propose('c0350000-0000-4000-8000-000000000006', 0)$q$,
        'P2006', 'arbiter never granted');
    PERFORM pg_temp.expect_fail($q$SELECT pg_temp.propose('c0350000-0000-4000-8000-000000000004', 0)$q$,
        'P2006', 'revoked arbiter');
    PERFORM pg_temp.expect_fail($q$SELECT pg_temp.propose('c0350000-0000-4000-8000-000000000003', 101)$q$,
        '22023', 'fee over 10%');
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'arbiter', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL, '[{"title":"a","amount":10}]', 0,
        NULL, NULL, NULL, gen_random_uuid())$q$, '22023', 'propose as arbiter');
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL, '[]', 0,
        NULL, NULL, NULL, gen_random_uuid())$q$, '22023', 'no milestones');
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL, '[{"title":"a","amount":-5}]', 0,
        NULL, NULL, NULL, gen_random_uuid())$q$, '22023', 'negative milestone');

    v_id := wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL,
        '[{"title":"design","amount":300},{"title":"build","amount":700}]', 100,
        NULL, NULL, NULL, v_key);
    IF wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL,
        '[{"title":"design","amount":300},{"title":"build","amount":700}]', 100,
        NULL, NULL, NULL, v_key) <> v_id THEN
        RAISE EXCEPTION 'fail: propose replay made a second contract';
    END IF;
    IF (SELECT currency::TEXT || total || '/' || arbiter_fee || '/' || terms_version
          || (poster_accepted_at IS NOT NULL) || (taker_accepted_at IS NULL)
          FROM wallet.contract WHERE id = v_id) <> 'credits1000/100/1truetrue' THEN
        RAISE EXCEPTION 'fail: proposed contract shape wrong';
    END IF;
    IF (SELECT count(*) FROM wallet.contract_milestone WHERE contract_id = v_id) <> 2 THEN
        RAISE EXCEPTION 'fail: milestones not written';
    END IF;
    PERFORM set_config('test.a', v_id::TEXT, false);
END;
$$;

-- A milestone amount written as a whole number in decimal or exponent form is
-- taken, in a proposal and in a change of terms; a fraction is not.
DO $$
DECLARE
    v_id UUID;
BEGIN
    v_id := wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL,
        '[{"title":"a","amount":100.0},{"title":"b","amount":2.50e1}]', 0,
        NULL, NULL, NULL, gen_random_uuid());
    IF (SELECT total FROM wallet.contract WHERE id = v_id) <> 125
       OR (SELECT string_agg(amount::TEXT, ',' ORDER BY seq) FROM wallet.contract_milestone WHERE contract_id = v_id) <> '100,25' THEN
        RAISE EXCEPTION 'fail: decimal-form amounts not taken as whole numbers';
    END IF;
    PERFORM wallet.service_contract_change_terms('c0350000-0000-4000-8000-000000000001', v_id, 1, NULL,
        '[{"title":"c","amount":3e2}]', NULL, NULL);
    IF (SELECT total FROM wallet.contract WHERE id = v_id) <> 300 THEN
        RAISE EXCEPTION 'fail: change_terms rejected an exponent-form amount';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_change_terms(
        'c0350000-0000-4000-8000-000000000001', %L, 2, NULL, '[{"title":"c","amount":1.5}]', NULL, NULL)$q$, v_id),
        '22023', 'fractional amount');
    PERFORM wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000001', v_id, NULL);
END;
$$;

-- Acceptance names a terms_version; a change bumps it and clears all three,
-- the editor's included.
DO $$
DECLARE
    v_id     UUID := current_setting('test.a')::uuid;
    v_poster BIGINT := pg_temp.bal('c0350000-0000-4000-8000-000000000001');
    v_ledger BIGINT;
BEGIN
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_accept(
        'c0350000-0000-4000-8000-000000000006', %L, 1, gen_random_uuid())$q$, v_id),
        'P2003', 'stranger accepts');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_accept(
        'c0350000-0000-4000-8000-000000000002', %L, 7, gen_random_uuid())$q$, v_id),
        'P2005', 'stale version accept');

    IF wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', v_id, 1, gen_random_uuid()) <> 'proposed' THEN
        RAISE EXCEPTION 'fail: two acceptances activated';
    END IF;

    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_change_terms(
        'c0350000-0000-4000-8000-000000000003', %L, 1, NULL, NULL, 50, NULL)$q$, v_id),
        'P2003', 'arbiter changes terms');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_change_terms(
        'c0350000-0000-4000-8000-000000000002', %L, 1, 'c0350000-0000-4000-8000-000000000004', NULL, NULL, NULL)$q$, v_id),
        'P2006', 'change to revoked arbiter');

    IF wallet.service_contract_change_terms('c0350000-0000-4000-8000-000000000002', v_id, 1, NULL, NULL, 50, NULL) <> 2 THEN
        RAISE EXCEPTION 'fail: change_terms did not bump version';
    END IF;
    IF (SELECT (poster_accepted_at IS NULL) AND (taker_accepted_at IS NULL) AND (arbiter_accepted_at IS NULL)
          FROM wallet.contract WHERE id = v_id) IS NOT TRUE THEN
        RAISE EXCEPTION 'fail: change_terms did not clear all three acceptances';
    END IF;

    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_accept(
        'c0350000-0000-4000-8000-000000000003', %L, 1, gen_random_uuid())$q$, v_id),
        'P2005', 'accept superseded version');
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000003', v_id, 2, gen_random_uuid());
    IF wallet.service_contract_accept('c0350000-0000-4000-8000-000000000001', v_id, 2, gen_random_uuid()) <> 'proposed'
       OR pg_temp.bal('c0350000-0000-4000-8000-000000000001') <> v_poster OR pg_temp.escrow() <> 0 THEN
        RAISE EXCEPTION 'fail: activated without the editor accepting the new terms';
    END IF;
    IF wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', v_id, 2,
           'aaaaaaaa-0000-4000-8000-000000000001') <> 'active' THEN
        RAISE EXCEPTION 'fail: third acceptance did not activate';
    END IF;
    IF pg_temp.bal('c0350000-0000-4000-8000-000000000001') <> v_poster - 1050 OR pg_temp.escrow() <> 1050 THEN
        RAISE EXCEPTION 'fail: activation moved % from poster, escrow holds %',
            v_poster - pg_temp.bal('c0350000-0000-4000-8000-000000000001'), pg_temp.escrow();
    END IF;
    SELECT escrow_ledger_id INTO v_ledger FROM wallet.contract WHERE id = v_id;
    IF NOT EXISTS (SELECT 1 FROM wallet.ledger WHERE id = v_ledger AND delta = -1050 AND source_kind = 'contract_escrow')
       OR NOT EXISTS (SELECT 1 FROM wallet.contract_event WHERE contract_id = v_id AND kind = 'activated' AND ledger_id = v_ledger) THEN
        RAISE EXCEPTION 'fail: activation ledger or event missing';
    END IF;

    IF wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', v_id, 2,
           'aaaaaaaa-0000-4000-8000-000000000001') <> 'active'
       OR pg_temp.escrow() <> 1050 THEN
        RAISE EXCEPTION 'fail: accept replay moved money again';
    END IF;
    PERFORM pg_temp.check_invariant('after activation');
END;
$$;

-- Submit is the taker's, release the poster's, less the marketplace fee.
DO $$
DECLARE
    v_id    UUID := current_setting('test.a')::uuid;
    v_taker BIGINT := pg_temp.bal('c0350000-0000-4000-8000-000000000002');
    v_key   UUID := gen_random_uuid();
BEGIN
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_submit(
        'c0350000-0000-4000-8000-000000000001', %L, 1, NULL)$q$, v_id), 'P2003', 'poster submits');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_release(
        'c0350000-0000-4000-8000-000000000001', %L, 1, gen_random_uuid())$q$, v_id), 'P2007', 'release unsubmitted');
    PERFORM wallet.service_contract_submit('c0350000-0000-4000-8000-000000000002', v_id, 1, 'done');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_release(
        'c0350000-0000-4000-8000-000000000002', %L, 1, gen_random_uuid())$q$, v_id), 'P2003', 'taker releases');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000003', %L, 1, 300, 'x', gen_random_uuid())$q$, v_id), 'P2002', 'decide while active');

    IF wallet.service_contract_release('c0350000-0000-4000-8000-000000000001', v_id, 1, v_key) <> 'released' THEN
        RAISE EXCEPTION 'fail: release status';
    END IF;
    IF pg_temp.bal('c0350000-0000-4000-8000-000000000002') <> v_taker + 297 THEN
        RAISE EXCEPTION 'fail: taker got %, expected 297', pg_temp.bal('c0350000-0000-4000-8000-000000000002') - v_taker;
    END IF;
    IF wallet.service_contract_release('c0350000-0000-4000-8000-000000000001', v_id, 1, v_key) <> 'released'
       OR pg_temp.bal('c0350000-0000-4000-8000-000000000002') <> v_taker + 297 THEN
        RAISE EXCEPTION 'fail: release replay paid twice';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM wallet.ledger l JOIN wallet.contract_milestone m ON m.fee_ledger_id = l.id
                    WHERE m.contract_id = v_id AND m.seq = 1 AND l.delta = 3 AND l.source_kind = 'contract_fee') THEN
        RAISE EXCEPTION 'fail: marketplace fee not paid to treasury';
    END IF;
    PERFORM pg_temp.check_invariant('after release');
END;
$$;

-- A dispute: only then the arbiter decides; their decision pays the fee.
DO $$
DECLARE
    v_id      UUID := current_setting('test.a')::uuid;
    v_poster  BIGINT := pg_temp.bal('c0350000-0000-4000-8000-000000000001');
    v_taker   BIGINT := pg_temp.bal('c0350000-0000-4000-8000-000000000002');
    v_arbiter BIGINT := pg_temp.bal('c0350000-0000-4000-8000-000000000003');
BEGIN
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_dispute(
        'c0350000-0000-4000-8000-000000000003', %L, 'x')$q$, v_id), 'P2003', 'arbiter disputes');
    PERFORM wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000002', v_id, 'not paid for build');
    IF (SELECT status FROM wallet.contract WHERE id = v_id) <> 'disputed'
       OR (SELECT dispute_deadline - dispute_opened_at FROM wallet.contract WHERE id = v_id) <> interval '7 days' THEN
        RAISE EXCEPTION 'fail: dispute not opened with a 7 day deadline';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_release(
        'c0350000-0000-4000-8000-000000000001', %L, 2, gen_random_uuid())$q$, v_id), 'P2007', 'release an open milestone while disputed');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000005', %L, 2, 200, 'x', gen_random_uuid())$q$, v_id), 'P2003', 'staff before escalation');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000001', %L, 2, 200, 'x', gen_random_uuid())$q$, v_id), 'P2003', 'poster decides');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000003', %L, 2, 701, 'x', gen_random_uuid())$q$, v_id), '22023', 'decide over amount');

    IF wallet.service_contract_decide('c0350000-0000-4000-8000-000000000003', v_id, 2, 200, 'partly done', gen_random_uuid()) <> 'split' THEN
        RAISE EXCEPTION 'fail: split decision status';
    END IF;
    IF pg_temp.bal('c0350000-0000-4000-8000-000000000002') <> v_taker + 198
       OR pg_temp.bal('c0350000-0000-4000-8000-000000000001') <> v_poster + 500
       OR pg_temp.bal('c0350000-0000-4000-8000-000000000003') <> v_arbiter + 50 THEN
        RAISE EXCEPTION 'fail: split paid taker %, poster %, arbiter %',
            pg_temp.bal('c0350000-0000-4000-8000-000000000002') - v_taker,
            pg_temp.bal('c0350000-0000-4000-8000-000000000001') - v_poster,
            pg_temp.bal('c0350000-0000-4000-8000-000000000003') - v_arbiter;
    END IF;
    IF (SELECT status::TEXT || fee_paid FROM wallet.contract WHERE id = v_id) <> 'completedtrue'
       OR (SELECT to_taker + to_poster FROM wallet.contract_milestone WHERE contract_id = v_id AND seq = 2) <> 700 THEN
        RAISE EXCEPTION 'fail: contract not completed with the fee paid';
    END IF;
    IF pg_temp.escrow() <> 0 THEN
        RAISE EXCEPTION 'fail: escrow holds % after completion', pg_temp.escrow();
    END IF;
    PERFORM pg_temp.check_invariant('after arbiter decision');
END;
$$;

-- The arbiter declines a dispute: staff decide, and the fee goes back to the poster.
DO $$
DECLARE
    v_id      UUID := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 100);
    v_poster  BIGINT;
    v_arbiter BIGINT := pg_temp.bal('c0350000-0000-4000-8000-000000000003');
BEGIN
    PERFORM pg_temp.activate(v_id);
    v_poster := pg_temp.bal('c0350000-0000-4000-8000-000000000001');
    PERFORM wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000001', v_id, 'late');
    PERFORM wallet.service_contract_decline('c0350000-0000-4000-8000-000000000003', v_id, 'conflict');
    IF (SELECT escalated_at IS NULL FROM wallet.contract WHERE id = v_id)
       OR NOT EXISTS (SELECT 1 FROM wallet.contract_event WHERE contract_id = v_id AND kind = 'escalated') THEN
        RAISE EXCEPTION 'fail: decline did not escalate';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000003', %L, 1, 300, 'x', gen_random_uuid())$q$, v_id), 'P2003', 'arbiter after escalation');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000006', %L, 1, 300, 'x', gen_random_uuid())$q$, v_id), 'P2003', 'non-staff after escalation');

    PERFORM wallet.service_contract_decide('c0350000-0000-4000-8000-000000000005', v_id, 1, 300, 'delivered', gen_random_uuid());
    IF wallet.service_contract_decide('c0350000-0000-4000-8000-000000000005', v_id, 2, 0, 'not delivered', gen_random_uuid()) <> 'refunded' THEN
        RAISE EXCEPTION 'fail: staff refund status';
    END IF;
    IF pg_temp.bal('c0350000-0000-4000-8000-000000000001') <> v_poster + 800
       OR pg_temp.bal('c0350000-0000-4000-8000-000000000003') <> v_arbiter THEN
        RAISE EXCEPTION 'fail: staff path gave poster %, arbiter %',
            pg_temp.bal('c0350000-0000-4000-8000-000000000001') - v_poster,
            pg_temp.bal('c0350000-0000-4000-8000-000000000003') - v_arbiter;
    END IF;
    IF (SELECT status::TEXT || fee_paid FROM wallet.contract WHERE id = v_id) <> 'completedfalse' THEN
        RAISE EXCEPTION 'fail: staff-decided contract should refund the fee';
    END IF;
    PERFORM pg_temp.check_invariant('after staff decision');
END;
$$;

-- dispute_deadline passing escalates through the sweep; staff may decide
-- a due dispute even before the sweep reaches it.
DO $$
DECLARE
    v_id  UUID := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 0);
    v_id2 UUID := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 10);
BEGIN
    PERFORM pg_temp.activate(v_id);
    PERFORM pg_temp.activate(v_id2);
    PERFORM wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000002', v_id, 'gone quiet');
    PERFORM wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000002', v_id2, 'gone quiet');
    IF wallet.service_contract_expire_disputes(100) <> 0 THEN
        RAISE EXCEPTION 'fail: sweep escalated a dispute before its deadline';
    END IF;
    UPDATE wallet.contract SET dispute_deadline = now() - interval '1 second' WHERE id IN (v_id, v_id2);

    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000003', %L, 1, 300, 'x', gen_random_uuid())$q$, v_id2), 'P2003', 'arbiter past deadline');
    PERFORM wallet.service_contract_decide('c0350000-0000-4000-8000-000000000005', v_id2, 1, 300, 'due', gen_random_uuid());
    IF (SELECT escalated_at IS NULL FROM wallet.contract WHERE id = v_id2) THEN
        RAISE EXCEPTION 'fail: staff decision past deadline did not record escalation';
    END IF;

    IF wallet.service_contract_expire_disputes(100) <> 1 THEN
        RAISE EXCEPTION 'fail: sweep did not escalate the due dispute';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM wallet.contract_event
                    WHERE contract_id = v_id AND kind = 'escalated' AND actor_id IS NULL) THEN
        RAISE EXCEPTION 'fail: sweep escalation event missing';
    END IF;
    PERFORM set_config('test.disputed', v_id::TEXT, false);
    PERFORM pg_temp.check_invariant('with open disputes');
END;
$$;

-- Cancel: any party while proposed; both while active, refunding what is unsettled.
DO $$
DECLARE
    v_p      UUID := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 20);
    v_a      UUID := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 20);
    v_poster BIGINT;
    v_taker  BIGINT;
BEGIN
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_cancel(
        'c0350000-0000-4000-8000-000000000003', %L, NULL)$q$, v_p), 'P2003', 'arbiter cancels');
    IF wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000002', v_p, 'changed mind') <> 'cancelled' THEN
        RAISE EXCEPTION 'fail: proposed contract did not cancel';
    END IF;

    PERFORM pg_temp.activate(v_a);
    PERFORM wallet.service_contract_submit('c0350000-0000-4000-8000-000000000002', v_a, 1, NULL);
    PERFORM wallet.service_contract_release('c0350000-0000-4000-8000-000000000001', v_a, 1, gen_random_uuid());
    v_poster := pg_temp.bal('c0350000-0000-4000-8000-000000000001');
    v_taker := pg_temp.bal('c0350000-0000-4000-8000-000000000002');
    IF wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000001', v_a, 'stop') <> 'active'
       OR wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000001', v_a, 'stop') <> 'active' THEN
        RAISE EXCEPTION 'fail: one party cancelled an active contract';
    END IF;
    IF wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000002', v_a, 'agreed') <> 'cancelled' THEN
        RAISE EXCEPTION 'fail: both asking did not cancel';
    END IF;
    IF pg_temp.bal('c0350000-0000-4000-8000-000000000001') <> v_poster + 720
       OR pg_temp.bal('c0350000-0000-4000-8000-000000000002') <> v_taker THEN
        RAISE EXCEPTION 'fail: cancel refunded % to poster', pg_temp.bal('c0350000-0000-4000-8000-000000000001') - v_poster;
    END IF;
    IF (SELECT string_agg(status::TEXT, ',' ORDER BY seq) FROM wallet.contract_milestone WHERE contract_id = v_a) <> 'released,refunded'
       OR (SELECT fee_paid FROM wallet.contract WHERE id = v_a) IS NOT FALSE THEN
        RAISE EXCEPTION 'fail: cancel left milestones or fee unsettled';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_cancel(
        'c0350000-0000-4000-8000-000000000001', %L, NULL)$q$, current_setting('test.disputed')), 'P2002', 'cancel while disputed');
    PERFORM pg_temp.check_invariant('after cancel');
END;
$$;

-- The arbiter declining a proposal withdraws them; the last acceptance escrows
-- or fails whole; khash escrows beside credits.
DO $$
DECLARE
    v_id   UUID := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 0);
    v_poor UUID;
    v_kh   UUID := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 50, 'khash');
BEGIN
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', v_id, 1, gen_random_uuid());
    PERFORM wallet.service_contract_decline('c0350000-0000-4000-8000-000000000003', v_id, 'busy');
    IF (SELECT arbiter_id IS NULL AND terms_version = 2 AND poster_accepted_at IS NULL AND taker_accepted_at IS NULL
          FROM wallet.contract WHERE id = v_id) IS NOT TRUE THEN
        RAISE EXCEPTION 'fail: decline did not withdraw the arbiter';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_accept(
        'c0350000-0000-4000-8000-000000000003', %L, 2, gen_random_uuid())$q$, v_id), 'P2003', 'withdrawn arbiter accepts');
    PERFORM wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000002', v_id, 'no arbiter');
    IF (SELECT status FROM wallet.contract WHERE id = v_id) <> 'cancelled' THEN
        RAISE EXCEPTION 'fail: proposal without an arbiter could not be cancelled';
    END IF;

    v_poor := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 0, 'credits', 'c0350000-0000-4000-8000-000000000007');
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', v_poor, 1, gen_random_uuid());
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_accept(
        'c0350000-0000-4000-8000-000000000003', %L, 1, gen_random_uuid())$q$, v_poor), '53100', 'activate without funds');
    IF (SELECT status FROM wallet.contract WHERE id = v_poor) <> 'proposed' THEN
        RAISE EXCEPTION 'fail: unfunded contract left proposed state';
    END IF;

    PERFORM pg_temp.activate(v_kh);
    IF pg_temp.escrow('khash') <> 1050 THEN
        RAISE EXCEPTION 'fail: khash escrow holds %', pg_temp.escrow('khash');
    END IF;
    PERFORM pg_temp.check_invariant('with khash');
END;
$$;

-- Revoking an arbiter escalates their open disputes, sends new ones straight
-- to staff, and stops their pending contracts from activating.
DO $$
DECLARE
    v_new   UUID;
    v_open  UUID;
    v_pend  UUID;
    v_last  UUID;
    v_key   UUID := gen_random_uuid();
    v_taker BIGINT;
BEGIN
    PERFORM wallet.service_grant_arbiter('c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000004');
    v_new := pg_temp.propose('c0350000-0000-4000-8000-000000000004', 0);
    v_open := pg_temp.propose('c0350000-0000-4000-8000-000000000004', 0);
    v_pend := pg_temp.propose('c0350000-0000-4000-8000-000000000004', 0);
    v_last := pg_temp.propose('c0350000-0000-4000-8000-000000000004', 0);
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', v_new, 1, gen_random_uuid());
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000004', v_new, 1, gen_random_uuid());
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', v_open, 1, gen_random_uuid());
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000004', v_open, 1, gen_random_uuid());
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000004', v_last, 1, gen_random_uuid());
    PERFORM wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000001', v_open, 'stalled');
    IF (SELECT escalated_at IS NOT NULL FROM wallet.contract WHERE id = v_open) THEN
        RAISE EXCEPTION 'fail: dispute with an eligible arbiter escalated at once';
    END IF;

    PERFORM wallet.service_revoke_arbiter('c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000004');
    IF NOT EXISTS (SELECT 1 FROM wallet.contract_event
                    WHERE contract_id = v_open AND kind = 'escalated' AND actor_role = 'staff') THEN
        RAISE EXCEPTION 'fail: revoke did not escalate the open dispute';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000004', %L, 1, 300, 'x', gen_random_uuid())$q$, v_open), 'P2003', 'revoked arbiter decides');
    v_taker := pg_temp.bal('c0350000-0000-4000-8000-000000000002');
    IF wallet.service_contract_decide('c0350000-0000-4000-8000-000000000005', v_open, 1, 300, 'done', v_key) <> 'released'
       OR wallet.service_contract_decide('c0350000-0000-4000-8000-000000000005', v_open, 1, 300, 'done', v_key) <> 'released'
       OR pg_temp.bal('c0350000-0000-4000-8000-000000000002') <> v_taker + 297 THEN
        RAISE EXCEPTION 'fail: staff decide or its replay paid taker %', pg_temp.bal('c0350000-0000-4000-8000-000000000002') - v_taker;
    END IF;

    PERFORM wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000001', v_new, 'stalled');
    IF (SELECT escalated_at IS NULL FROM wallet.contract WHERE id = v_new) THEN
        RAISE EXCEPTION 'fail: dispute with a revoked arbiter not escalated';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_accept(
        'c0350000-0000-4000-8000-000000000004', %L, 1, gen_random_uuid())$q$, v_pend), 'P2006', 'revoked arbiter accepts');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_accept(
        'c0350000-0000-4000-8000-000000000002', %L, 1, gen_random_uuid())$q$, v_last), 'P2006', 'activation with a revoked arbiter');
    IF (SELECT status FROM wallet.contract WHERE id = v_last) <> 'proposed' THEN
        RAISE EXCEPTION 'fail: contract with a revoked arbiter activated';
    END IF;
    PERFORM pg_temp.check_invariant('after revoked arbiter');
END;
$$;

-- A decision's replay is the decider's alone, and a release key is no decision;
-- a decision key is no release either.
DO $$
DECLARE
    v_id  UUID := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 0);
    v_rel UUID := gen_random_uuid();
    v_dec UUID := gen_random_uuid();
BEGIN
    PERFORM pg_temp.activate(v_id);
    PERFORM wallet.service_contract_submit('c0350000-0000-4000-8000-000000000002', v_id, 1, NULL);
    PERFORM wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000002', v_id, 'slow');
    PERFORM wallet.service_contract_release('c0350000-0000-4000-8000-000000000001', v_id, 1, v_rel);
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000002', %L, 1, 0, 'x', %L)$q$, v_id, v_rel), 'P2003', 'taker replays a release key as a decision');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000003', %L, 1, 0, 'x', %L)$q$, v_id, v_rel), 'P2003', 'arbiter replays a release key as a decision');
    IF wallet.service_contract_release('c0350000-0000-4000-8000-000000000001', v_id, 1, v_rel) <> 'released' THEN
        RAISE EXCEPTION 'fail: release replay';
    END IF;

    IF wallet.service_contract_decide('c0350000-0000-4000-8000-000000000003', v_id, 2, 700, 'done', v_dec) <> 'released'
       OR wallet.service_contract_decide('c0350000-0000-4000-8000-000000000003', v_id, 2, 700, 'done', v_dec) <> 'released' THEN
        RAISE EXCEPTION 'fail: arbiter decide or its replay';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000003', %L, 2, 200, 'done', %L)$q$, v_id, v_dec), '40001', 'arbiter replays a decision with another payout');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000005', %L, 2, 700, 'x', %L)$q$, v_id, v_dec), 'P2003', 'staff replays the arbiter''s decision');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000002', %L, 2, 700, 'x', %L)$q$, v_id, v_dec), 'P2003', 'taker replays the arbiter''s decision');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_release(
        'c0350000-0000-4000-8000-000000000001', %L, 2, %L)$q$, v_id, v_dec), 'P2007', 'poster replays a decision key as a release');
    IF (SELECT status FROM wallet.contract WHERE id = v_id) <> 'completed' THEN
        RAISE EXCEPTION 'fail: replay contract did not complete';
    END IF;
    PERFORM pg_temp.check_invariant('after decision replays');
END;
$$;

-- A proposal by the taker; terms changed by the poster; gig links checked;
-- completion by release alone refunds the fee; release still works in a dispute.
DO $$
DECLARE
    v_t      UUID;
    v_r      UUID;
    v_d      UUID;
    v_poster BIGINT;
BEGIN
    v_t := wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000002', 'taker', 'c0350000-0000-4000-8000-000000000001',
        'c0350000-0000-4000-8000-000000000003', NULL, '[{"title":"one","amount":1000}]', 100,
        NULL, NULL, NULL, gen_random_uuid());
    IF (SELECT poster_id = 'c0350000-0000-4000-8000-000000000001' AND taker_accepted_at IS NOT NULL
               AND poster_accepted_at IS NULL FROM wallet.contract WHERE id = v_t) IS NOT TRUE THEN
        RAISE EXCEPTION 'fail: taker proposal shape';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_submit(
        'c0350000-0000-4000-8000-000000000002', %L, 1, NULL)$q$, v_t), 'P2002', 'submit while proposed');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_dispute(
        'c0350000-0000-4000-8000-000000000001', %L, 'x')$q$, v_t), 'P2002', 'dispute while proposed');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_change_terms(
        'c0350000-0000-4000-8000-000000000001', %L, 1, NULL, NULL, 101, NULL)$q$, v_t), '22023', 'fee over 10%% by change');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_change_terms(
        'c0350000-0000-4000-8000-000000000001', %L, 1, NULL, '[{"title":"one","amount":900}]', NULL, NULL)$q$, v_t),
        '22023', 'milestones shrink under the fee cap');

    PERFORM wallet.service_grant_arbiter('c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000007');
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000003', v_t, 1, gen_random_uuid());
    IF wallet.service_contract_change_terms('c0350000-0000-4000-8000-000000000001', v_t, 1,
           'c0350000-0000-4000-8000-000000000007', NULL, NULL, NULL) <> 2 THEN
        RAISE EXCEPTION 'fail: arbiter change did not bump version';
    END IF;
    IF (SELECT arbiter_id = 'c0350000-0000-4000-8000-000000000007' AND poster_accepted_at IS NULL
               AND taker_accepted_at IS NULL AND arbiter_accepted_at IS NULL
          FROM wallet.contract WHERE id = v_t) IS NOT TRUE THEN
        RAISE EXCEPTION 'fail: arbiter change did not clear all three acceptances';
    END IF;
    PERFORM wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000001', v_t, NULL);

    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL, '[{"title":"a","amount":10}]', 0,
        NULL, gen_random_uuid(), NULL, gen_random_uuid())$q$, 'P2004', 'gig not the poster''s');
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL, '[{"title":"a","amount":10}]', 0,
        NULL, NULL, gen_random_uuid(), gen_random_uuid())$q$, 'P2004', 'application not the taker''s');

    v_r := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 30);
    PERFORM pg_temp.activate(v_r);
    PERFORM wallet.service_contract_submit('c0350000-0000-4000-8000-000000000002', v_r, 1, NULL);
    PERFORM wallet.service_contract_submit('c0350000-0000-4000-8000-000000000002', v_r, 2, NULL);
    v_poster := pg_temp.bal('c0350000-0000-4000-8000-000000000001');
    PERFORM wallet.service_contract_release('c0350000-0000-4000-8000-000000000001', v_r, 1, gen_random_uuid());
    PERFORM wallet.service_contract_release('c0350000-0000-4000-8000-000000000001', v_r, 2, gen_random_uuid());
    IF (SELECT status::TEXT || fee_paid FROM wallet.contract WHERE id = v_r) <> 'completedfalse'
       OR pg_temp.bal('c0350000-0000-4000-8000-000000000001') <> v_poster + 30 THEN
        RAISE EXCEPTION 'fail: completion by release did not refund the fee';
    END IF;
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_dispute(
        'c0350000-0000-4000-8000-000000000001', %L, 'x')$q$, v_r), 'P2002', 'dispute when completed');

    v_d := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 0);
    PERFORM pg_temp.activate(v_d);
    PERFORM wallet.service_contract_submit('c0350000-0000-4000-8000-000000000002', v_d, 1, NULL);
    PERFORM wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000002', v_d, 'build late');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_submit(
        'c0350000-0000-4000-8000-000000000002', %L, 2, NULL)$q$, v_d), 'P2002', 'submit while disputed');
    IF wallet.service_contract_release('c0350000-0000-4000-8000-000000000001', v_d, 1, gen_random_uuid()) <> 'released'
       OR (SELECT status FROM wallet.contract WHERE id = v_d) <> 'disputed' THEN
        RAISE EXCEPTION 'fail: release during a dispute';
    END IF;

    -- Staff who are a party never decide; rolled back so nothing is left held.
    BEGIN
        v_d := wallet.service_contract_propose(
            'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000005',
            'c0350000-0000-4000-8000-000000000003', NULL, '[{"title":"a","amount":10}]', 0,
            NULL, NULL, NULL, gen_random_uuid());
        PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000005', v_d, 1, gen_random_uuid());
        PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000003', v_d, 1, gen_random_uuid());
        PERFORM wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000001', v_d, 'x');
        PERFORM wallet.service_contract_decline('c0350000-0000-4000-8000-000000000003', v_d, NULL);
        PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
            'c0350000-0000-4000-8000-000000000005', %L, 1, 10, 'x', gen_random_uuid())$q$, v_d), 'P2003', 'staff party decides');
        RAISE EXCEPTION 'test rollback';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM <> 'test rollback' THEN
            RAISE;
        END IF;
    END;

    IF EXISTS (SELECT 1 FROM wallet.contract_milestone
                WHERE (to_taker > 0 AND released_ledger_id IS NULL)
                   OR (to_poster > 0 AND refund_ledger_id IS NULL)
                   OR (to_taker >= 100 AND fee_ledger_id IS NULL))
       OR EXISTS (SELECT 1 FROM wallet.contract
                   WHERE fee_settled_at IS NOT NULL AND arbiter_fee > 0 AND fee_ledger_id IS NULL) THEN
        RAISE EXCEPTION 'fail: an escrow move has no ledger row';
    END IF;
    PERFORM pg_temp.check_invariant('after more rules');
END;
$$;

-- Every state change wrote an event; events are append-only.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM wallet.contract c
         WHERE c.status IN ('active', 'disputed', 'completed')
           AND NOT EXISTS (SELECT 1 FROM wallet.contract_event e WHERE e.contract_id = c.id AND e.kind = 'activated')
    ) THEN
        RAISE EXCEPTION 'fail: an active contract has no activated event';
    END IF;
    IF (SELECT string_agg(kind::TEXT || ':' || COALESCE(actor_role::TEXT, '-'), ',' ORDER BY id)
          FROM wallet.contract_event WHERE contract_id = current_setting('test.a')::uuid)
       <> 'proposed:poster,accepted:taker,terms_changed:taker,accepted:arbiter,accepted:poster,accepted:taker,activated:taker,'
          'milestone_submitted:taker,milestone_released:poster,dispute_opened:taker,milestone_decided:arbiter,completed:arbiter' THEN
        RAISE EXCEPTION 'fail: event sequence for the first contract was %',
            (SELECT string_agg(kind::TEXT, ',' ORDER BY id) FROM wallet.contract_event
              WHERE contract_id = current_setting('test.a')::uuid);
    END IF;
    PERFORM pg_temp.expect_fail('UPDATE wallet.contract_event SET reason = NULL', '42501', 'event update');
    PERFORM pg_temp.expect_fail('DELETE FROM wallet.contract_event', '42501', 'event delete');
END;
$$;

RESET ROLE;

-- Proxies take the caller from the JWT.
DO $$
DECLARE
    v_n INTEGER;
BEGIN
    PERFORM set_config('request.jwt.claims', '', true);
    SET LOCAL ROLE authenticated;
    PERFORM pg_temp.expect_fail('SELECT public.proxy_contract_detail(gen_random_uuid())', '28000', 'proxy without a caller');

    PERFORM set_config('request.jwt.claims',
        '{"sub":"c0350000-0000-4000-8000-000000000001","role":"authenticated"}', true);
    SELECT count(*) INTO v_n FROM public.proxy_contract_list_mine('poster', NULL, 100, NULL, NULL);
    IF v_n < 5 THEN
        RAISE EXCEPTION 'fail: proxy list_mine returned % contracts', v_n;
    END IF;
    IF public.proxy_contract_detail(current_setting('test.a')::uuid) -> 'contract' ->> 'status' <> 'completed' THEN
        RAISE EXCEPTION 'fail: proxy detail';
    END IF;
    PERFORM pg_temp.expect_fail($q$SELECT wallet.service_contract_detail(
        'c0350000-0000-4000-8000-000000000001', gen_random_uuid())$q$, '42501', 'authenticated calls a service function');

    PERFORM set_config('request.jwt.claims',
        '{"sub":"c0350000-0000-4000-8000-000000000006","role":"authenticated"}', true);
    PERFORM pg_temp.expect_fail(format('SELECT public.proxy_contract_detail(%L)', current_setting('test.a')),
        'P2001', 'stranger reads detail');
    SELECT count(*) INTO v_n FROM public.proxy_contract_list_mine(NULL, NULL, 100, NULL, NULL);
    IF v_n <> 0 THEN
        RAISE EXCEPTION 'fail: stranger lists % contracts', v_n;
    END IF;

    PERFORM set_config('request.jwt.claims',
        '{"sub":"c0350000-0000-4000-8000-000000000005","role":"authenticated"}', true);
    IF jsonb_array_length(public.proxy_contract_detail(current_setting('test.a')::uuid) -> 'events') < 6 THEN
        RAISE EXCEPTION 'fail: staff detail events';
    END IF;
END;
$$;

-- A contract run end to end through the proxies, each call as its JWT caller.
DO $$
DECLARE
    v_id    UUID;
    v_taker BIGINT := pg_temp.bal('c0350000-0000-4000-8000-000000000002');
BEGIN
    SET LOCAL ROLE authenticated;
    PERFORM set_config('request.jwt.claims', '{"sub":"c0350000-0000-4000-8000-000000000001"}', true);
    v_id := public.proxy_contract_propose('poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL, '[{"title":"p","amount":500}]', 0,
        NULL, NULL, NULL, gen_random_uuid());
    PERFORM set_config('request.jwt.claims', '{"sub":"c0350000-0000-4000-8000-000000000002"}', true);
    IF public.proxy_contract_accept(v_id, 1, gen_random_uuid()) <> 'proposed' THEN
        RAISE EXCEPTION 'fail: proxy accept by taker';
    END IF;
    PERFORM set_config('request.jwt.claims', '{"sub":"c0350000-0000-4000-8000-000000000003"}', true);
    IF public.proxy_contract_accept(v_id, 1, gen_random_uuid()) <> 'active' THEN
        RAISE EXCEPTION 'fail: proxy accept by arbiter did not activate';
    END IF;
    PERFORM set_config('request.jwt.claims', '{"sub":"c0350000-0000-4000-8000-000000000002"}', true);
    PERFORM public.proxy_contract_submit(v_id, 1, 'done');
    PERFORM pg_temp.expect_fail(format('SELECT public.proxy_contract_release(%L, 1, gen_random_uuid())', v_id),
        'P2003', 'taker releases through the proxy');
    PERFORM set_config('request.jwt.claims', '{"sub":"c0350000-0000-4000-8000-000000000001"}', true);
    IF public.proxy_contract_release(v_id, 1, gen_random_uuid()) <> 'released' THEN
        RAISE EXCEPTION 'fail: proxy release';
    END IF;
    PERFORM pg_temp.expect_fail('SELECT public.proxy_contract_expire_disputes(10)', 'P2003', 'non-staff sweep');
    PERFORM set_config('request.jwt.claims', '{"sub":"c0350000-0000-4000-8000-000000000005"}', true);
    PERFORM public.proxy_contract_expire_disputes(10);
    RESET ROLE;
    IF pg_temp.bal('c0350000-0000-4000-8000-000000000002') <> v_taker + 495
       OR (SELECT status FROM wallet.contract WHERE id = v_id) <> 'completed' THEN
        RAISE EXCEPTION 'fail: proxy flow paid taker %', pg_temp.bal('c0350000-0000-4000-8000-000000000002') - v_taker;
    END IF;
END;
$$;

-- Settle everything left, so Contract Escrow is empty and the down may run.
SET ROLE service_role;
DO $$
DECLARE
    r RECORD;
    m RECORD;
BEGIN
    UPDATE wallet.contract SET dispute_deadline = now() - interval '1 second' WHERE status = 'disputed';
    PERFORM wallet.service_contract_expire_disputes(1000);
    FOR r IN SELECT id FROM wallet.contract WHERE status = 'disputed' LOOP
        FOR m IN SELECT seq FROM wallet.contract_milestone
                  WHERE contract_id = r.id AND status IN ('open', 'submitted') LOOP
            PERFORM wallet.service_contract_decide('c0350000-0000-4000-8000-000000000005', r.id, m.seq, 0,
                'test teardown', gen_random_uuid());
        END LOOP;
    END LOOP;
    FOR r IN SELECT id FROM wallet.contract WHERE status = 'active' LOOP
        PERFORM wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000001', r.id, 'teardown');
        PERFORM wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000002', r.id, 'teardown');
    END LOOP;
    IF pg_temp.escrow('credits') <> 0 OR pg_temp.escrow('khash') <> 0 THEN
        RAISE EXCEPTION 'fail: escrow holds % credits, % khash after every contract settled',
            pg_temp.escrow('credits'), pg_temp.escrow('khash');
    END IF;
    PERFORM pg_temp.check_invariant('after teardown');
END;
$$;
RESET ROLE;

-- Two sessions retrying one proposal at once get the same contract; the down
-- guard waits out an activation in flight and then sees its escrow.
CREATE EXTENSION IF NOT EXISTS dblink SCHEMA extensions;

DO $$
DECLARE
    v_conn TEXT := format('host=127.0.0.1 port=5432 dbname=%s user=postgres password=postgres', current_database());
    v_key  UUID := gen_random_uuid();
    v_call TEXT;
    v_a    UUID;
    v_b    UUID;
BEGIN
    v_call := format($q$SELECT wallet.service_contract_propose(
        'c0350000-0000-4000-8000-000000000001', 'poster', 'c0350000-0000-4000-8000-000000000002',
        'c0350000-0000-4000-8000-000000000003', NULL, '[{"title":"a","amount":10}]', 0,
        NULL, NULL, NULL, %L)$q$, v_key);
    PERFORM extensions.dblink_connect('race_a', v_conn);
    PERFORM extensions.dblink_connect('race_b', v_conn);
    PERFORM extensions.dblink_exec('race_a', 'SET ROLE service_role');
    PERFORM extensions.dblink_exec('race_b', 'SET ROLE service_role');
    PERFORM extensions.dblink_exec('race_a', 'BEGIN');
    SELECT id INTO v_a FROM extensions.dblink('race_a', v_call) AS r(id UUID);
    PERFORM extensions.dblink_send_query('race_b', v_call);
    PERFORM pg_sleep(0.5);
    IF extensions.dblink_is_busy('race_b') = 0 THEN
        RAISE EXCEPTION 'fail: second proposal did not wait for the first';
    END IF;
    PERFORM extensions.dblink_exec('race_a', 'COMMIT');
    SELECT id INTO v_b FROM extensions.dblink_get_result('race_b') AS r(id UUID);
    PERFORM extensions.dblink_disconnect('race_a');
    PERFORM extensions.dblink_disconnect('race_b');
    IF v_b IS DISTINCT FROM v_a
       OR (SELECT count(*) FROM wallet.contract WHERE proposed_by = 'c0350000-0000-4000-8000-000000000001'
              AND idempotency_key = v_key) <> 1 THEN
        RAISE EXCEPTION 'fail: concurrent proposal retries returned % and %', v_a, v_b;
    END IF;
    PERFORM wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000001', v_a, NULL);
END;
$$;

DO $$
DECLARE
    v_id UUID := pg_temp.propose('c0350000-0000-4000-8000-000000000003', 0);
BEGIN
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', v_id, 1, gen_random_uuid());
    PERFORM set_config('test.guard', v_id::TEXT, false);
END;
$$;

DO $$
DECLARE
    v_conn TEXT := format('host=127.0.0.1 port=5432 dbname=%s user=postgres password=postgres', current_database());
    v_id   UUID := current_setting('test.guard')::uuid;
    v_err  TEXT;
BEGIN
    PERFORM extensions.dblink_connect('act', v_conn);
    PERFORM extensions.dblink_connect('down', v_conn);
    PERFORM extensions.dblink_exec('act', 'SET ROLE service_role');
    PERFORM extensions.dblink_exec('act', 'BEGIN');
    PERFORM * FROM extensions.dblink('act', format(
        $q$SELECT wallet.service_contract_accept('c0350000-0000-4000-8000-000000000003', %L, 1, gen_random_uuid())::TEXT$q$,
        v_id)) AS r(s TEXT);
    PERFORM extensions.dblink_exec('down', 'SET app.allow_marketplace_unsafe_down = on');
    PERFORM extensions.dblink_exec('down', 'BEGIN');
    PERFORM extensions.dblink_send_query('down', 'SELECT wallet.contract_drop_guard()::TEXT');
    PERFORM pg_sleep(0.5);
    IF extensions.dblink_is_busy('down') = 0 THEN
        RAISE EXCEPTION 'fail: down guard did not wait for the activation in flight';
    END IF;
    PERFORM extensions.dblink_exec('act', 'COMMIT');
    BEGIN
        PERFORM * FROM extensions.dblink_get_result('down') AS r(s TEXT);
    EXCEPTION WHEN OTHERS THEN
        v_err := SQLERRM;
    END;
    PERFORM extensions.dblink_disconnect('act');
    PERFORM extensions.dblink_disconnect('down');
    IF v_err IS NULL OR v_err NOT LIKE '%Contract Escrow still holds money%' THEN
        RAISE EXCEPTION 'fail: down guard passed over a committed activation (%)', v_err;
    END IF;
    PERFORM wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000001', v_id, 'teardown');
    PERFORM wallet.service_contract_cancel('c0350000-0000-4000-8000-000000000002', v_id, 'teardown');
    IF pg_temp.escrow('credits') <> 0 THEN
        RAISE EXCEPTION 'fail: escrow holds % after the guard test', pg_temp.escrow('credits');
    END IF;
END;
$$;

-- A dispute opened while its arbiter is revoked is escalated either way, and
-- a regrant does not hand it back.
DO $$
DECLARE
    v_id UUID;
BEGIN
    PERFORM wallet.service_grant_arbiter('c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000004');
    v_id := pg_temp.propose('c0350000-0000-4000-8000-000000000004', 0);
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000002', v_id, 1, gen_random_uuid());
    PERFORM wallet.service_contract_accept('c0350000-0000-4000-8000-000000000004', v_id, 1, gen_random_uuid());
    IF (SELECT status FROM wallet.contract WHERE id = v_id) <> 'active' THEN
        RAISE EXCEPTION 'fail: race contract did not activate';
    END IF;
    PERFORM set_config('test.race', v_id::TEXT, false);
END;
$$;

DO $$
DECLARE
    v_conn TEXT := format('host=127.0.0.1 port=5432 dbname=%s user=postgres password=postgres', current_database());
    v_id   UUID := current_setting('test.race')::uuid;
BEGIN
    PERFORM extensions.dblink_connect('dispute', v_conn);
    PERFORM extensions.dblink_connect('revoke', v_conn);
    PERFORM extensions.dblink_exec('dispute', 'SET ROLE service_role');
    PERFORM extensions.dblink_exec('revoke', 'SET ROLE service_role');
    PERFORM extensions.dblink_exec('dispute', 'BEGIN');
    PERFORM * FROM extensions.dblink('dispute', format(
        $q$SELECT wallet.service_contract_dispute('c0350000-0000-4000-8000-000000000001', %L, 'stalled')::TEXT$q$,
        v_id)) AS r(s TEXT);
    PERFORM extensions.dblink_send_query('revoke',
        $q$SELECT wallet.service_revoke_arbiter('c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000004')::TEXT$q$);
    PERFORM pg_sleep(0.5);
    IF extensions.dblink_is_busy('revoke') = 0 THEN
        RAISE EXCEPTION 'fail: revoke did not wait for the dispute in flight';
    END IF;
    PERFORM extensions.dblink_exec('dispute', 'COMMIT');
    PERFORM * FROM extensions.dblink_get_result('revoke') AS r(s TEXT);
    PERFORM extensions.dblink_disconnect('dispute');
    PERFORM extensions.dblink_disconnect('revoke');

    IF (SELECT escalated_at IS NULL FROM wallet.contract WHERE id = v_id) THEN
        RAISE EXCEPTION 'fail: dispute raced past the revoke unescalated';
    END IF;
    PERFORM wallet.service_grant_arbiter('c0350000-0000-4000-8000-000000000005', 'c0350000-0000-4000-8000-000000000004');
    PERFORM pg_temp.expect_fail(format($q$SELECT wallet.service_contract_decide(
        'c0350000-0000-4000-8000-000000000004', %L, 1, 300, 'x', gen_random_uuid())$q$, v_id), 'P2003', 'regranted arbiter decides an escalated dispute');
    PERFORM wallet.service_contract_decide('c0350000-0000-4000-8000-000000000005', v_id, 1, 0, 'teardown', gen_random_uuid());
    PERFORM wallet.service_contract_decide('c0350000-0000-4000-8000-000000000005', v_id, 2, 0, 'teardown', gen_random_uuid());
    IF pg_temp.escrow('credits') <> 0 THEN
        RAISE EXCEPTION 'fail: escrow holds % after the race test', pg_temp.escrow('credits');
    END IF;
END;
$$;

-- Arbiter grants alone still need the opt-in before the down drops them.
DO $$
BEGIN
    BEGIN
        TRUNCATE wallet.contract_event, wallet.contract_milestone, wallet.contract;
        PERFORM set_config('app.allow_marketplace_unsafe_down', 'off', true);
        BEGIN
            PERFORM wallet.contract_drop_guard();
        EXCEPTION WHEN OTHERS THEN
            IF SQLERRM NOT LIKE '%wallet.arbiter has rows%' THEN
                RAISE;
            END IF;
            RAISE EXCEPTION USING ERRCODE = 'P0099', MESSAGE = 'refused';
        END;
        RAISE EXCEPTION 'fail: down guard passed with arbiter grants and no opt-in';
    EXCEPTION WHEN SQLSTATE 'P0099' THEN
        NULL;
    END;
    IF NOT EXISTS (SELECT 1 FROM wallet.contract) THEN
        RAISE EXCEPTION 'fail: guard test did not roll back';
    END IF;
END;
$$;

DO $$
BEGIN
    IF (SELECT min(ref_no) FROM wallet.contract) <= 900
       OR (SELECT min(id) FROM wallet.contract_milestone) <= 950 THEN
        RAISE EXCEPTION 'fail: contract or milestone ref reuses one the ledger already holds';
    END IF;
END;
$$;

DROP EXTENSION dblink;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regclass('wallet.contract') IS NOT NULL
       OR to_regclass('wallet.arbiter') IS NOT NULL
       OR to_regtype('wallet.contract_status') IS NOT NULL
       OR EXISTS (SELECT 1 FROM pg_proc WHERE proname LIKE 'proxy\_contract\_%' OR proname LIKE 'service\_contract\_%'
                  OR proname = 'jobboard_contract_link_check') THEN
        RAISE EXCEPTION 'fail: contract objects survive rollback';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM wallet.account WHERE id = '00000000-0000-0000-0000-000000000003') THEN
        RAISE EXCEPTION 'fail: Contract Escrow dropped while its ledger rows remain';
    END IF;
END;
$$;

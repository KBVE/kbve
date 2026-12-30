-- Companion test fixtures for 20261223024158_jobboard_engagement_contract.
-- Run via: ./test-migration.sh 20261223024158_jobboard_engagement_contract

-- SEED
INSERT INTO auth.users (id) VALUES
    ('c0354000-0000-4000-8000-000000000001'),  -- poster
    ('c0354000-0000-4000-8000-000000000002'),  -- taker
    ('c0354000-0000-4000-8000-000000000003')   -- arbiter
ON CONFLICT DO NOTHING;

INSERT INTO jobboard.gigs (id, poster_id, vertical_id, title, status, published_at)
SELECT g.id, 'c0354000-0000-4000-8000-000000000001', (SELECT min(id) FROM jobboard.verticals), 'Gig', 4, now()
  FROM (VALUES ('c0354000-0000-4000-8000-0000000000a1'::uuid),
               ('c0354000-0000-4000-8000-0000000000a2'::uuid)) AS g(id)
ON CONFLICT DO NOTHING;

INSERT INTO jobboard.engagements (id, gig_id, poster_id, taker_id) VALUES
    ('c0354000-0000-4000-8000-0000000000b1', 'c0354000-0000-4000-8000-0000000000a1',
     'c0354000-0000-4000-8000-000000000001', 'c0354000-0000-4000-8000-000000000002')
ON CONFLICT DO NOTHING;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_poster UUID := 'c0354000-0000-4000-8000-000000000001';
    v_taker  UUID := 'c0354000-0000-4000-8000-000000000002';
    v_arb    UUID := 'c0354000-0000-4000-8000-000000000003';
    v_eng    UUID := 'c0354000-0000-4000-8000-0000000000b1';
    v_id     UUID;
BEGIN
    IF (SELECT contract_id FROM jobboard.engagements WHERE id = v_eng) IS NOT NULL THEN
        RAISE EXCEPTION 'fail: an engagement from before the migration has a contract';
    END IF;

    INSERT INTO wallet.arbiter (user_id, granted_by) VALUES (v_arb, v_arb)
    ON CONFLICT (user_id) DO UPDATE SET revoked_at = NULL, revoked_by = NULL;
    v_id := wallet.service_contract_propose(v_poster, 'poster', v_taker, v_arb, 'credits',
        '[{"title": "work", "amount": 100}]', 0, NULL,
        'c0354000-0000-4000-8000-0000000000a1', NULL, v_eng);

    BEGIN
        UPDATE jobboard.engagements SET contract_id = gen_random_uuid() WHERE id = v_eng;
        RAISE EXCEPTION 'fail: an engagement names a contract that does not exist';
    EXCEPTION WHEN foreign_key_violation THEN NULL;
    END;

    UPDATE jobboard.engagements SET contract_id = v_id WHERE id = v_eng;

    BEGIN
        INSERT INTO jobboard.engagements (gig_id, poster_id, taker_id, contract_id)
        VALUES ('c0354000-0000-4000-8000-0000000000a2', v_poster, v_taker, v_id);
        RAISE EXCEPTION 'fail: two engagements share one contract';
    EXCEPTION WHEN unique_violation THEN NULL;
    END;

    BEGIN
        UPDATE jobboard.engagements SET agreed_rate = 0 WHERE id = v_eng;
        RAISE EXCEPTION 'fail: an engagement agreed on nothing';
    EXCEPTION WHEN check_violation THEN NULL;
    END;

    IF has_table_privilege('authenticated', 'jobboard.engagements', 'SELECT')
       OR has_table_privilege('anon', 'jobboard.engagements', 'SELECT') THEN
        RAISE EXCEPTION 'fail: engagements is readable past the service';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'jobboard' AND table_name = 'engagements' 
                  AND column_name IN ('contract_id', 'arbiter_id', 'agreed_rate', 'proposal_sent_at')) THEN
        RAISE EXCEPTION 'fail: a column survives the rollback';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM jobboard.engagements WHERE id = 'c0354000-0000-4000-8000-0000000000b1') THEN
        RAISE EXCEPTION 'fail: the rollback lost an engagement';
    END IF;
END;
$$;

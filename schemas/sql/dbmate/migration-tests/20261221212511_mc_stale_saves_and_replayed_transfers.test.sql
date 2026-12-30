-- An older save loses to a newer one, and a batch of transfers sent twice is
-- recorded once.

-- SEED
DELETE FROM mc.player WHERE server_id = 'stale_save_test';
DELETE FROM mc.container WHERE server_id = 'stale_save_test';
DELETE FROM mc.transfer WHERE server_id = 'stale_save_test';

CREATE OR REPLACE FUNCTION public.__mc_save(p_level INT, p_at TIMESTAMPTZ) RETURNS INT LANGUAGE plpgsql AS $$
BEGIN
    PERFORM mc.service_save_player(jsonb_build_object(
        'player_uuid', 'a1360000000040008000000000000130', 'server_id', 'stale_save_test',
        'player_name', 'probe', 'experience_level', p_level, 'captured_at', p_at));
    PERFORM mc.service_save_container(jsonb_build_object(
        'container_id', 'chest', 'custom_name', p_level::text, 'captured_at', p_at), 'stale_save_test');
    IF (SELECT custom_name::int FROM mc.container WHERE server_id = 'stale_save_test')
       <> (SELECT xp_level FROM mc.player WHERE server_id = 'stale_save_test') THEN
        RAISE EXCEPTION 'fail: player and container disagree';
    END IF;
    RETURN (SELECT xp_level FROM mc.player WHERE server_id = 'stale_save_test');
END;
$$;

CREATE OR REPLACE FUNCTION public.__mc_batch(VARIADIC p_ids TEXT[]) RETURNS JSONB LANGUAGE sql AS $$
    SELECT jsonb_agg(jsonb_build_object('transfer_id', i, 'server_id', 'stale_save_test',
               'source_container_id', 'a', 'dest_container_id', 'b')) FROM unnest(p_ids) i
$$;

-- ASSERT_AFTER_UP
DO $$
BEGIN
    IF public.__mc_save(1, now() - interval '60 s') <> 1
       OR public.__mc_save(3, now() - interval '30 s') <> 3
       OR public.__mc_save(2, now() - interval '45 s') <> 3 THEN
        RAISE EXCEPTION 'fail: an older save replaced a newer one';
    END IF;
    IF public.__mc_save(4, now() + interval '1 day') <> 4 THEN
        RAISE EXCEPTION 'fail: a save from a fast clock was refused';
    END IF;
END;
$$;
DO $$
BEGIN
    IF public.__mc_save(5, clock_timestamp()) <> 5 OR public.__mc_save(6, NULL) <> 6 THEN
        RAISE EXCEPTION 'fail: a save from a fast clock shut out the next one';
    END IF;
    UPDATE mc.player SET captured_at = now() + interval '1 day' WHERE server_id = 'stale_save_test';
    UPDATE mc.container SET captured_at = now() + interval '1 day' WHERE server_id = 'stale_save_test';
    IF public.__mc_save(7, clock_timestamp() - interval '1 s') <> 7 THEN
        RAISE EXCEPTION 'fail: a future stamp stored before the cap shut out a save';
    END IF;
    IF mc.service_record_transfers(public.__mc_batch('t136a', 't136b')) <> 2
       OR mc.service_record_transfers(public.__mc_batch('t136a', 't136b', 't136c')) <> 1 THEN
        RAISE EXCEPTION 'fail: a batch sent again counted old transfers as new';
    END IF;
    IF (SELECT count(*) FROM mc.transfer WHERE server_id = 'stale_save_test') <> 3 THEN
        RAISE EXCEPTION 'fail: a batch sent again was not recorded once';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
BEGIN
    IF public.__mc_save(2, now() - interval '1 day') <> 2 THEN
        RAISE EXCEPTION 'fail: the old save is not last-write-wins';
    END IF;
    BEGIN
        PERFORM mc.service_record_transfers(public.__mc_batch('t136a'));
        RAISE EXCEPTION 'fail: the old ledger took a transfer twice';
    EXCEPTION WHEN unique_violation THEN NULL;
    END;
END;
$$;
DROP FUNCTION public.__mc_save(INT, TIMESTAMPTZ), public.__mc_batch(TEXT[]);
DELETE FROM mc.player WHERE server_id = 'stale_save_test';
DELETE FROM mc.container WHERE server_id = 'stale_save_test';
DELETE FROM mc.transfer WHERE server_id = 'stale_save_test';

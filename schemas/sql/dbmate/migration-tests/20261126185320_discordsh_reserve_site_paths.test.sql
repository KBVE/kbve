-- Companion test fixtures for 20261126185320_discordsh_reserve_site_paths.
-- Run via: ./test-migration.sh 20261126185320_discordsh_reserve_site_paths
--
-- After up the site's policy paths and built pages are reserved and refused
-- as names, the names reserved before are untouched, and an ordinary name is
-- still free. After down the rows stay.

-- SEED
SELECT 1;

-- ASSERT_AFTER_UP
DO $$
DECLARE
    r RECORD;
    n TEXT;
BEGIN
    FOREACH n IN ARRAY ARRAY['eula', 'tos', 'disclaimer', 'cookies', 'chat', 'offline', '404'] LOOP
        SELECT * INTO r FROM discordsh.service_vanity_check(n);
        IF r.available OR r.message <> 'That name is reserved.' THEN
            RAISE EXCEPTION 'fail: % is not reserved: %', n, r;
        END IF;
    END LOOP;
    IF (SELECT count(*) FROM discordsh.vanity_reserved
         WHERE name IN ('legal', 'privacy', 'terms') AND reason = 'site path') <> 3 THEN
        RAISE EXCEPTION 'fail: the earlier policy names changed';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_check('policytest');
    IF NOT r.available THEN
        RAISE EXCEPTION 'fail: an ordinary name is refused: %', r;
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
BEGIN
    IF (SELECT count(*) FROM discordsh.vanity_reserved
         WHERE name IN ('eula', 'tos', 'disclaimer', 'cookies', 'chat', 'offline', '404')) <> 7 THEN
        RAISE EXCEPTION 'fail: down removed a reservation';
    END IF;
END;
$$;

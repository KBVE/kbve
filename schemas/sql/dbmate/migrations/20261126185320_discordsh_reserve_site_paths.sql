-- migrate:up

-- ============================================================
-- DISCORDSH — reserve the site's own paths that are still claimable.
--
-- discordsh-web answers /eula, /tos, /disclaimer and /cookies with a
-- redirect to kbve.com/legal, and /chat, /offline and /404 are built
-- pages; both win before a name is looked up, so a rented name of the
-- same spelling would never resolve. Adds rows only: a name already
-- reserved is left as it is.
--
-- Depends on: 20261031150000_discordsh_vanity
-- ============================================================

INSERT INTO discordsh.vanity_reserved (name, reason)
SELECT n, 'site path'
FROM unnest(ARRAY['eula', 'tos', 'disclaimer', 'cookies', 'chat', 'offline', '404']) AS n
ON CONFLICT (name) DO NOTHING;

DO $$
DECLARE
    n TEXT;
BEGIN
    IF (SELECT count(*) FROM discordsh.vanity_reserved
         WHERE name IN ('eula', 'tos', 'disclaimer', 'cookies', 'chat', 'offline', '404')) <> 7 THEN
        RAISE EXCEPTION 'a site path is not reserved';
    END IF;
    FOREACH n IN ARRAY ARRAY['eula', 'tos', 'disclaimer', 'cookies', 'chat', 'offline', '404'] LOOP
        IF discordsh.vanity_taken(n) THEN
            RAISE EXCEPTION 'discord.sh/% is already held; reclaim it first', n;
        END IF;
    END LOOP;
END;
$$;

-- migrate:down

-- A staff reclaim also writes vanity_reserved, so the rows stay.
SELECT 1;

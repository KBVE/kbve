-- Companion test fixtures for 20261028120000_discordsh_listings.
-- Run via: ./test-migration.sh 20261028120000_discordsh_listings
--
-- A server listed before the split must come through whole, its guild
-- vault reference included. A vote cast by a signed-in user must count,
-- all-time and for the month, and keep counting past the first: the old
-- guard froze vote_count and the old cast replaced the previous vote.

-- SEED

DELETE FROM discordsh.servers WHERE server_id LIKE '9000000000000000%';

INSERT INTO auth.users (id) VALUES
    ('d5000000-0000-4000-8000-000000000001'),
    ('d5000000-0000-4000-8000-000000000002'),
    ('d5000000-0000-4000-8000-000000000003')
ON CONFLICT (id) DO NOTHING;

INSERT INTO discordsh.servers (
    server_id, owner_id, name, summary, invite_code, categories, tags,
    member_count, status
)
VALUES (
    '900000000000000001', 'd5000000-0000-4000-8000-000000000001',
    'Seeded Guild', 'Listed before the split', 'seededguild', '{1}', '{retro}',
    420, 1
);

INSERT INTO discordsh.votes (server_id, user_id)
VALUES ('900000000000000001', 'd5000000-0000-4000-8000-000000000002');

INSERT INTO discordsh.guild_tokens (server_id, token_name, service, vault_key)
VALUES ('900000000000000001', 'seeded', 'github',
        'guild/900000000000000001/tokens/github/seeded');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    l discordsh.listings;
    s discordsh.servers;
BEGIN
    SELECT * INTO l FROM discordsh.listings WHERE listing_id = '900000000000000001';
    IF l.listing_id IS NULL OR l.kind <> 'server' OR l.name <> 'Seeded Guild'
       OR l.owner_id <> 'd5000000-0000-4000-8000-000000000001'
       OR l.status <> 1 OR l.vote_count <> 1 OR l.categories <> '{1}' THEN
        RAISE EXCEPTION 'fail: seeded server did not move to listings whole: %', l;
    END IF;

    SELECT * INTO s FROM discordsh.servers WHERE server_id = '900000000000000001';
    IF s.invite_code <> 'seededguild' OR s.member_count <> 420 OR s.kind <> 'server' THEN
        RAISE EXCEPTION 'fail: servers row lost its guild fields: %', s;
    END IF;

    IF (SELECT votes FROM discordsh.listing_vote_months
         WHERE listing_id = '900000000000000001'
           AND month = date_trunc('month', NOW() AT TIME ZONE 'UTC')::date) <> 1 THEN
        RAISE EXCEPTION 'fail: the seeded vote was not counted into its month';
    END IF;

    IF l.verified_at IS NULL THEN
        RAISE EXCEPTION 'fail: the guild already holding vault tokens was not confirmed';
    END IF;
    IF NOT discordsh.verify_guild_owner('900000000000000001', 'd5000000-0000-4000-8000-000000000001') THEN
        RAISE EXCEPTION 'fail: verify_guild_owner no longer sees the owner';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.guild_tokens WHERE server_id = '900000000000000001') THEN
        RAISE EXCEPTION 'fail: the guild lost its vault tokens';
    END IF;
END;
$$;

-- A signed-in user votes through the proxy.
BEGIN;
SET LOCAL ROLE authenticated;
SET LOCAL request.jwt.claims = '{"role":"authenticated","sub":"d5000000-0000-4000-8000-000000000003"}';
DO $$
DECLARE
    r RECORD;
BEGIN
    SELECT * INTO r FROM discordsh.proxy_cast_vote('900000000000000001');
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: first vote refused: %', r.message;
    END IF;

    SELECT * INTO r FROM discordsh.proxy_cast_vote('900000000000000001');
    IF r.success OR r.message NOT LIKE 'Vote cooldown active%' THEN
        RAISE EXCEPTION 'fail: second vote inside 12h should hit the cooldown, got %', r;
    END IF;

    BEGIN
        PERFORM 1 FROM discordsh.votes LIMIT 1;
        RAISE EXCEPTION 'fail: authenticated can read votes';
    EXCEPTION WHEN insufficient_privilege THEN
        NULL;
    END;

    BEGIN
        UPDATE discordsh.listings SET vote_count = 9999 WHERE listing_id = '900000000000000001';
        RAISE EXCEPTION 'fail: authenticated can write listings directly';
    EXCEPTION WHEN insufficient_privilege THEN
        NULL;
    END;
END;
$$;
COMMIT;

DO $$
BEGIN
    IF (SELECT vote_count FROM discordsh.listings WHERE listing_id = '900000000000000001') <> 2 THEN
        RAISE EXCEPTION 'fail: a signed-in vote did not raise vote_count';
    END IF;
    IF (SELECT votes FROM discordsh.listing_vote_months
         WHERE listing_id = '900000000000000001'
           AND month = date_trunc('month', NOW() AT TIME ZONE 'UTC')::date) <> 2 THEN
        RAISE EXCEPTION 'fail: a signed-in vote did not raise the month';
    END IF;
END;
$$;

-- Votes are kept, not replaced: a vote older than the cooldown stays
-- when the same voter votes again.
DO $$
BEGIN
    -- trg_votes_protect_created_at holds created_at; go around it.
    ALTER TABLE discordsh.votes DISABLE TRIGGER trg_discordsh_votes_protect_created_at;
    UPDATE discordsh.votes SET created_at = NOW() - INTERVAL '13 hours'
     WHERE listing_id = '900000000000000001'
       AND user_id = 'd5000000-0000-4000-8000-000000000003';
    ALTER TABLE discordsh.votes ENABLE TRIGGER trg_discordsh_votes_protect_created_at;
END;
$$;

DO $$
DECLARE
    r RECORD;
BEGIN
    SELECT * INTO r FROM discordsh.service_cast_vote(
        '900000000000000001', 'd5000000-0000-4000-8000-000000000003');
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: vote after the cooldown refused: %', r.message;
    END IF;
    IF (SELECT count(*) FROM discordsh.votes
         WHERE listing_id = '900000000000000001'
           AND user_id = 'd5000000-0000-4000-8000-000000000003') <> 2 THEN
        RAISE EXCEPTION 'fail: a repeat vote replaced the earlier one';
    END IF;
    IF (SELECT vote_count FROM discordsh.listings WHERE listing_id = '900000000000000001') <> 3 THEN
        RAISE EXCEPTION 'fail: repeat vote not counted all-time';
    END IF;
END;
$$;

-- Submitting writes both rows; slug and invite are unique.
DO $$
DECLARE
    r RECORD;
BEGIN
    SELECT * INTO r FROM discordsh.service_submit_server(
        'd5000000-0000-4000-8000-000000000002', '900000000000000002',
        'Second Guild', 'Submitted after the split', 'secondguild',
        p_slug => 'second-guild');
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: submit refused: %', r.message;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.listings l
                     JOIN discordsh.servers s ON s.server_id = l.listing_id
                    WHERE l.listing_id = '900000000000000002'
                      AND l.slug = 'second-guild' AND l.status = 2
                      AND s.invite_code = 'secondguild') THEN
        RAISE EXCEPTION 'fail: submit did not write the listing and its servers row';
    END IF;

    SELECT * INTO r FROM discordsh.service_submit_server(
        'd5000000-0000-4000-8000-000000000003', '900000000000000003',
        'Copycat', 'Takes an invite that is not its own', 'secondguild');
    IF r.success THEN
        RAISE EXCEPTION 'fail: a second server took an invite already listed';
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.listings WHERE listing_id = '900000000000000003') THEN
        RAISE EXCEPTION 'fail: a refused submit left its listing row behind';
    END IF;

    SELECT * INTO r FROM discordsh.service_submit_server(
        'd5000000-0000-4000-8000-000000000003', '900000000000000003',
        'Copycat', 'Takes a slug that is not its own', 'copycat',
        p_slug => 'second-guild');
    IF r.success THEN
        RAISE EXCEPTION 'fail: a second listing took a slug already used';
    END IF;

    SELECT * INTO r FROM discordsh.service_submit_server(
        'd5000000-0000-4000-8000-000000000003', '900000000000000003',
        'Bad Slug', 'Slug with a capital', 'badslug', p_slug => 'Bad-Slug');
    IF r.success THEN
        RAISE EXCEPTION 'fail: a slug outside [a-z0-9-] was accepted';
    END IF;
END;
$$;

-- A bot listing cannot carry a servers row, nor a server a bots row.
DO $$
BEGIN
    INSERT INTO discordsh.listings (listing_id, kind, owner_id, name, summary, status)
    VALUES ('900000000000000004', 'bot', 'd5000000-0000-4000-8000-000000000002',
            'Helper Bot', 'A bot listing', 1);
    INSERT INTO discordsh.bots (bot_id) VALUES ('900000000000000004');

    BEGIN
        INSERT INTO discordsh.servers (server_id, invite_code)
        VALUES ('900000000000000004', 'botguild');
        RAISE EXCEPTION 'fail: a servers row hung off a bot listing';
    EXCEPTION WHEN foreign_key_violation THEN
        NULL;
    END;

    BEGIN
        INSERT INTO discordsh.bots (bot_id) VALUES ('900000000000000001');
        RAISE EXCEPTION 'fail: a bots row hung off a server listing';
    EXCEPTION WHEN foreign_key_violation THEN
        NULL;
    END;
END;
$$;

-- Bots are voted for through the same path.
DO $$
DECLARE
    r RECORD;
BEGIN
    SELECT * INTO r FROM discordsh.service_cast_vote(
        '900000000000000004', 'd5000000-0000-4000-8000-000000000003');
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: vote for a bot refused: %', r.message;
    END IF;
END;
$$;

-- A vote is not an edit; an update that leaves the slug out keeps it.
DO $$
DECLARE
    r RECORD;
BEGIN
    IF (SELECT updated_at FROM discordsh.listings WHERE listing_id = '900000000000000004') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a vote stamped updated_at on a listing never edited';
    END IF;

    SELECT * INTO r FROM discordsh.service_update_server(
        'd5000000-0000-4000-8000-000000000002', '900000000000000002',
        'Second Guild', 'Edited without a slug', 'secondguild');
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: owner update refused: %', r.message;
    END IF;
    IF (SELECT slug FROM discordsh.listings WHERE listing_id = '900000000000000002') IS DISTINCT FROM 'second-guild' THEN
        RAISE EXCEPTION 'fail: an update without p_slug cleared the slug';
    END IF;
    IF (SELECT updated_at FROM discordsh.listings WHERE listing_id = '900000000000000002') IS NULL THEN
        RAISE EXCEPTION 'fail: an edit did not stamp updated_at';
    END IF;

    SELECT * INTO r FROM discordsh.service_update_server(
        'd5000000-0000-4000-8000-000000000003', '900000000000000002',
        'Hijacked', 'Not mine', 'secondguild');
    IF r.success THEN
        RAISE EXCEPTION 'fail: a non-owner updated a listing';
    END IF;
    SELECT * INTO r FROM discordsh.service_update_server(
        NULL, '900000000000000002', 'Hijacked', 'No owner', 'secondguild');
    IF r.success THEN
        RAISE EXCEPTION 'fail: a null owner updated a listing';
    END IF;

    IF discordsh.verify_guild_owner('900000000000000004', 'd5000000-0000-4000-8000-000000000002') THEN
        RAISE EXCEPTION 'fail: verify_guild_owner accepted a bot listing';
    END IF;
    IF discordsh.verify_guild_owner('900000000000000002', 'd5000000-0000-4000-8000-000000000002') THEN
        RAISE EXCEPTION 'fail: verify_guild_owner accepted an unconfirmed claim';
    END IF;
END;
$$;

-- Votes can only be added or removed, so the counters cannot drift.
BEGIN;
SET LOCAL ROLE service_role;
DO $$
BEGIN
    UPDATE discordsh.votes SET created_at = NOW() WHERE listing_id = '900000000000000001';
    RAISE EXCEPTION 'fail: service_role can edit votes';
EXCEPTION WHEN insufficient_privilege THEN
    NULL;
END;
$$;
COMMIT;

-- The public sees active listings only, and never their owner.
UPDATE discordsh.listings SET status = 3 WHERE listing_id = '900000000000000004';
BEGIN;
SET LOCAL ROLE anon;
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM discordsh.listings WHERE listing_id = '900000000000000001')
       OR NOT EXISTS (SELECT 1 FROM discordsh.servers WHERE server_id = '900000000000000001')
       OR NOT EXISTS (SELECT 1 FROM discordsh.listing_vote_months WHERE listing_id = '900000000000000001') THEN
        RAISE EXCEPTION 'fail: anon cannot see an active listing';
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.listings WHERE listing_id IN ('900000000000000002', '900000000000000004'))
       OR EXISTS (SELECT 1 FROM discordsh.bots WHERE bot_id = '900000000000000004')
       OR EXISTS (SELECT 1 FROM discordsh.listing_vote_months WHERE listing_id = '900000000000000004') THEN
        RAISE EXCEPTION 'fail: anon sees a pending or hidden listing';
    END IF;
    BEGIN
        PERFORM owner_id FROM discordsh.listings LIMIT 1;
        RAISE EXCEPTION 'fail: anon can read owner_id';
    EXCEPTION WHEN insufficient_privilege THEN
        NULL;
    END;
END;
$$;
COMMIT;

-- The list sorts by this month and reports both totals.
DO $$
DECLARE
    r RECORD;
BEGIN
    SELECT * INTO r FROM public.proxy_list_servers(50, 1, 'votes', NULL)
     WHERE server_id = '900000000000000001';
    IF r.server_id IS NULL OR r.vote_count <> 3 OR r.month_votes <> 3
       OR r.invite_code <> 'seededguild' OR r.member_count <> 420 THEN
        RAISE EXCEPTION 'fail: list row is wrong: %', r;
    END IF;
    IF EXISTS (SELECT 1 FROM public.proxy_list_servers(50, 1, 'votes', NULL)
                WHERE server_id = '900000000000000004') THEN
        RAISE EXCEPTION 'fail: the server list includes a bot';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    s RECORD;
BEGIN
    IF to_regclass('discordsh.listings') IS NOT NULL
       OR to_regclass('discordsh.bots') IS NOT NULL
       OR to_regclass('discordsh.listing_vote_months') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: rollback left the listing tables';
    END IF;

    SELECT server_id, name, owner_id, status, vote_count, invite_code INTO s
      FROM discordsh.servers WHERE server_id = '900000000000000001';
    IF s.name <> 'Seeded Guild' OR s.status <> 1 OR s.invite_code <> 'seededguild'
       OR s.owner_id <> 'd5000000-0000-4000-8000-000000000001' THEN
        RAISE EXCEPTION 'fail: rollback did not put the server back whole: %', s;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.guild_tokens WHERE server_id = '900000000000000001') THEN
        RAISE EXCEPTION 'fail: rollback lost the guild''s vault tokens';
    END IF;

    -- One row per voter per server again: two voters, two rows.
    IF (SELECT count(*) FROM discordsh.votes WHERE server_id = '900000000000000001') <> 2
       OR s.vote_count <> 2 THEN
        RAISE EXCEPTION 'fail: rollback should leave each voter''s latest vote, count %', s.vote_count;
    END IF;
END;
$$;

DELETE FROM discordsh.servers WHERE server_id LIKE '9000000000000000%';

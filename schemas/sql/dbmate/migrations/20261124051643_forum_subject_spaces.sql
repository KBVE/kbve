-- migrate:up

-- ============================================================
-- FORUM — add the civics, markets, tech and lounge spaces.
--
-- A space is what a thread is about; where it came from and its
-- finer subject are tags (#cityvote, #elections, #rust).
-- Adds rows only: a slug that already exists is left as it is.
--
-- Depends on: 20261027120100_forum_thread_listings
-- ============================================================

INSERT INTO forum.spaces (slug, name, description, allowed_types, sort_order) VALUES
    (
        'civics',
        'Civics',
        'How places are run and who decides: governments, elections, laws, cities and public life. Use tags like #elections, #government, #cities, #justice, #health, #education, #climate, #world to filter.',
        ARRAY['discussion', 'question', 'guide', 'poll', 'megathread']::forum.thread_type[],
        60
    ),
    (
        'markets',
        'Markets',
        'Money and the economy: companies, stocks, crypto, jobs and the cost of living. Use tags like #economy, #stocks, #crypto to filter. For talking about markets, not for buying and selling here.',
        ARRAY['discussion', 'question', 'guide', 'poll', 'megathread']::forum.thread_type[],
        70
    ),
    (
        'tech',
        'Tech',
        'Code, AI, hardware and self-hosting. Use tags like #rust, #docker, #ai, #unreal to filter. Bugs in KBVE projects go to Support.',
        ARRAY['discussion', 'question', 'guide', 'showcase', 'poll', 'megathread']::forum.thread_type[],
        80
    ),
    (
        'lounge',
        'Lounge',
        'Everything else: introductions, humor and off-topic. Use tags like #introductions, #satire to filter.',
        ARRAY['discussion', 'question', 'showcase', 'poll', 'megathread']::forum.thread_type[],
        90
    )
ON CONFLICT (slug) DO NOTHING;

DO $$
BEGIN
    IF (SELECT count(*) FROM forum.spaces
         WHERE slug IN ('civics', 'markets', 'tech', 'lounge')
           AND status = 'active' AND post_policy = 'open') <> 4 THEN
        RAISE EXCEPTION 'a space with one of these names already exists and is not open';
    END IF;
END;
$$;

-- migrate:down

-- Deleting a space cascades to its threads, so the rows stay.
SELECT 1;

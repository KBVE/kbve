-- migrate:up

-- The regex rows 20261128194543 seeded from profile.username_banlist were
-- written for usernames: `f*ck` matches the "ck" of "check", `a$$` any line
-- ending in "a". The chat gateway has always left them out; once it reads
-- the published snapshot they would apply, so they keep only the profile
-- surface. Plain words and the link markers are untouched.

WITH moved AS (
    UPDATE firewall.words
       SET surfaces = '{profile}', updated_at = now()
     WHERE match_kind = 'regex'
       AND category IN ('profanity', 'slur')
       AND created_by = 'system:dbmate'
       AND 'chat' = ANY (surfaces::text[])
    RETURNING id
)
INSERT INTO firewall.actions (kind, actor, target, reason)
SELECT 'word_change', 'system:dbmate', id::text, 'username regex off chat (20261205212406)'
  FROM moved;

-- migrate:down

WITH moved AS (
    UPDATE firewall.words w
       SET surfaces = '{chat,profile}', updated_at = now()
     WHERE w.surfaces = '{profile}'
       AND EXISTS (SELECT 1 FROM firewall.actions a
                    WHERE a.target = w.id::text
                      AND a.reason = 'username regex off chat (20261205212406)')
    RETURNING id
)
INSERT INTO firewall.actions (kind, actor, target, reason)
SELECT 'word_change', 'system:dbmate', id::text, 'username regex back on chat (20261205212406 down)'
  FROM moved;

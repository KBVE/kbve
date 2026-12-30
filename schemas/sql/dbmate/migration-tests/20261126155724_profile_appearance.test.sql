-- Companion test fixtures for 20261126155724_profile_appearance.
-- Run via: ./test-migration.sh 20261126155724_profile_appearance

-- SEED

INSERT INTO auth.users (id)
VALUES
    ('a7000000-0000-4000-8000-000000000001'),
    ('a7000000-0000-4000-8000-000000000002')
ON CONFLICT (id) DO NOTHING;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    amy constant uuid := 'a7000000-0000-4000-8000-000000000001';
    ben constant uuid := 'a7000000-0000-4000-8000-000000000002';
    good_links constant jsonb := '[{"kind":"github","handle":"kbve"},{"kind":"bluesky","handle":"kbve.bsky.social"},{"kind":"itch","handle":"kbve"},{"kind":"youtube","handle":"kb.ve_tv"}]';
    more_links constant jsonb := '[{"kind":"x","handle":"kbve_x"},{"kind":"twitch","handle":"kbve"},{"kind":"steam","handle":"kbve-1"}]';
    r jsonb;
BEGIN
    r := profile.service_set_appearance(amy, '1594671581654-cc7ed83167bb', 'Hi there', 'Building', '#3a7bd5', '#101418', good_links);
    IF r ->> 'bio' <> 'Hi there' OR r -> 'links' <> good_links THEN
        RAISE EXCEPTION 'fail: a valid appearance did not round-trip: %', r;
    END IF;

    r := profile.service_set_appearance(amy, NULL, NULL, NULL, NULL, NULL, more_links);
    IF r -> 'links' <> more_links THEN
        RAISE EXCEPTION 'fail: the other three kinds did not round-trip: %', r;
    END IF;

    -- Replacing clears what the new write leaves out.
    r := profile.service_set_appearance(amy, NULL, NULL, NULL, NULL, NULL, NULL);
    IF r ->> 'bio' IS NOT NULL OR r -> 'links' <> '[]'::jsonb THEN
        RAISE EXCEPTION 'fail: a replacing write kept old fields: %', r;
    END IF;

    -- Text people write with marks still goes in.
    r := profile.service_set_appearance(ben, NULL, U&'cafe\0301 a\0301\0323\0302 \2764\FE0F \05D1\05BC\05B8\05BD\0591 \0E01\0E49', 'Vi' || U&'\1EC7' || 't', NULL, NULL, NULL);
    IF r ->> 'status' <> 'Vi' || U&'\1EC7' || 't' THEN
        RAISE EXCEPTION 'fail: marked text was refused or changed: %', r;
    END IF;
    DELETE FROM profile.appearance WHERE user_id = ben;

    -- The proto's shape: colours under colors, unset fields absent.
    r := profile.service_set_appearance(amy, '1594671581654-cc7ed83167bb', NULL, NULL, '#3a7bd5', NULL, NULL);
    IF r -> 'colors' <> '{"accent":"#3a7bd5"}'::jsonb OR r ? 'accent_color' OR r ? 'bio' OR r ? 'status'
       OR NOT (r ? 'user_id' AND r ? 'updated_at' AND r ? 'links') THEN
        RAISE EXCEPTION 'fail: an appearance is not in the proto shape: %', r;
    END IF;
    IF profile.service_get_appearance(amy) <> r THEN
        RAISE EXCEPTION 'fail: get and set disagree: % vs %', profile.service_get_appearance(amy), r;
    END IF;

    r := profile.service_set_appearance(amy, NULL, NULL, NULL, NULL, NULL, NULL);
    IF r ? 'colors' THEN
        RAISE EXCEPTION 'fail: unset colours read back as an object: %', r;
    END IF;

    IF profile.service_get_appearance(ben) IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a member with no row read one back';
    END IF;
END $$;

-- Each refused value, one block apiece so a pass cannot hide behind another.
DO $$
DECLARE
    amy constant uuid := 'a7000000-0000-4000-8000-000000000001';
    bad record;
BEGIN
    FOR bad IN
        SELECT * FROM (VALUES
            ('banner url',       'https://images.unsplash.com/photo-1', NULL, NULL, NULL, NULL, NULL::jsonb),
            ('banner css',       '1594671581654-cc7ed83167bb); x', NULL, NULL, NULL, NULL, NULL),
            ('links not array',  NULL, NULL, NULL, NULL, NULL, '{}'::jsonb),
            ('not an object',    NULL, NULL, NULL, NULL, NULL, '[1]'),
            ('six links',        NULL, NULL, NULL, NULL, NULL, '[{"kind":"github","handle":"a"},{"kind":"x","handle":"a"},{"kind":"bluesky","handle":"a.bsky.social"},{"kind":"youtube","handle":"aaa"},{"kind":"twitch","handle":"aaaa"},{"kind":"steam","handle":"aa"}]'),
            ('repeated kind',    NULL, NULL, NULL, NULL, NULL, '[{"kind":"github","handle":"a"},{"kind":"github","handle":"b"}]'),
            ('missing handle',   NULL, NULL, NULL, NULL, NULL, '[{"kind":"github"}]'),
            ('extra url key',    NULL, NULL, NULL, NULL, NULL, '[{"kind":"github","handle":"a","url":"https://evil.example"}]'),
            ('handle not string',NULL, NULL, NULL, NULL, NULL, '[{"kind":"github","handle":1}]'),
            ('website kind',     NULL, NULL, NULL, NULL, NULL, '[{"kind":"website","handle":"example.com"}]'),
            ('unknown kind',     NULL, NULL, NULL, NULL, NULL, '[{"kind":"myspace","handle":"a"}]'),
            ('github url', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','github','handle','https://evil.example'))),
            ('github slash', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','github','handle','kbve/../evil'))),
            ('github upper', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','github','handle','KBVE'))),
            ('github dash end', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','github','handle','kbve-'))),
            ('github too long', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','github','handle',repeat('a', 40)))),
            ('x too long', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','x','handle','abcdefghijklmnop'))),
            ('x dot', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','x','handle','a.b'))),
            ('bluesky no dot', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','bluesky','handle','kbve'))),
            ('bluesky punycode', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','bluesky','handle','xn--80ak6aa92e.com'))),
            ('bluesky at', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','bluesky','handle','@kbve.bsky.social'))),
            ('youtube at', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','youtube','handle','@kbve'))),
            ('youtube short', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','youtube','handle','ab'))),
            ('twitch short', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','twitch','handle','abc'))),
            ('discord kind', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','discord','handle','abc123'))),
            ('itch www', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','itch','handle','www'))),
            ('itch api', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','itch','handle','api'))),
            ('itch punycode', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','itch','handle','xn--80ak6aa92e'))),
            ('youtube upper', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','youtube','handle','KBVE'))),
            ('bluesky 256', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','bluesky','handle',repeat('a',63)||'.'||repeat('b',63)||'.'||repeat('c',63)||'.'||repeat('d',61)||'.io'))),
            ('bluesky label 64', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','bluesky','handle',repeat('a',64)||'.com'))),
            ('steam slash', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','steam','handle','a/b'))),
            ('itch dot', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','itch','handle','evil.example'))),
            ('handle newline', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','github','handle',E'a\nb'))),
            ('handle bidi', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','x','handle',U&'a\202Eb'))),
            ('handle empty', NULL, NULL, NULL, NULL, NULL, jsonb_build_array(jsonb_build_object('kind','twitch','handle',''))),
            ('bio newline',      NULL, E'line\nbreak', NULL, NULL, NULL, NULL),
            ('bio blank',        NULL, '   ', NULL, NULL, NULL, NULL),
            ('bio too long',     NULL, repeat('a', 161), NULL, NULL, NULL, NULL),
            ('status too long',  NULL, NULL, repeat('a', 81), NULL, NULL, NULL),
            ('accent upper',     NULL, NULL, NULL, '#3A7BD5', NULL, NULL),
            ('accent name',      NULL, NULL, NULL, 'red', NULL, NULL),
            ('accent css',       NULL, NULL, NULL, '#3a7bd5;x', NULL, NULL),
            ('backdrop short',   NULL, NULL, NULL, NULL, '#fff', NULL),
            ('bio bidi',         NULL, U&'hello \202Eevil', NULL, NULL, NULL, NULL),
            ('bio line sep',     NULL, U&'a\2028b', NULL, NULL, NULL, NULL),
            ('bio c1 control',   NULL, U&'a\0085b', NULL, NULL, NULL, NULL),
            ('bio tag chars',    NULL, U&'hi\+0E0041\+0E0042', NULL, NULL, NULL, NULL),
            ('bio arabic cf',    NULL, U&'\0600x', NULL, NULL, NULL, NULL),
            ('bio hangul filler',NULL, U&'\3164', NULL, NULL, NULL, NULL),
            ('bio braille blank',NULL, U&'\2800', NULL, NULL, NULL, NULL),
            ('status zwj',       NULL, NULL, U&'a\200Db', NULL, NULL, NULL),
            ('status blank',     NULL, NULL, U&'\3000\00A0 ', NULL, NULL, NULL),
            ('status control',   NULL, NULL, E'a\x01', NULL, NULL, NULL),
            ('bio cgj only',     NULL, U&'\034F', NULL, NULL, NULL, NULL),
            ('bio marks only',   NULL, U&'\0301\0301', NULL, NULL, NULL, NULL),
            ('bio vs16 only',    NULL, U&'\FE0F', NULL, NULL, NULL, NULL),
            ('bio vs256 only',   NULL, U&'\+0E0100', NULL, NULL, NULL, NULL),
            ('bio khmer inh',    NULL, U&'\17B4', NULL, NULL, NULL, NULL),
            ('status enclosing', NULL, NULL, U&' \20DD', NULL, NULL, NULL),
            ('bio five marks',   NULL, U&'a\0300\0301\0302\0303\0304', NULL, NULL, NULL, NULL),
            ('bio mixed stack',  NULL, U&'a\0300\1DC0\20D0\FE20\0483', NULL, NULL, NULL, NULL),
            ('bio hebrew stack', NULL, U&'a\0591\0591\0591\0591\0591', NULL, NULL, NULL, NULL),
            ('bio arabic stack', NULL, U&'\0628\0610\0610\0610\0610\0610', NULL, NULL, NULL, NULL),
            ('bio music stack',  NULL, U&'a\+01D167\+01D167\+01D167\+01D167\+01D167', NULL, NULL, NULL, NULL),
            ('bio hebrew only',  NULL, U&'\0591', NULL, NULL, NULL, NULL),
            ('bio music only',   NULL, U&'\+01D17B', NULL, NULL, NULL, NULL),
            ('bio null note',    NULL, U&'\+01D159', NULL, NULL, NULL, NULL),
            ('bio khitan filler',NULL, U&'\+016FE4', NULL, NULL, NULL, NULL),
            ('bio object repl',  NULL, U&'\FFFC', NULL, NULL, NULL, NULL),
            ('bio unassigned tag',NULL, U&'a\+0E0000', NULL, NULL, NULL, NULL)
        ) AS t(name, banner, bio, status, accent, backdrop, links)
    LOOP
        BEGIN
            PERFORM profile.service_set_appearance(amy, bad.banner, bad.bio, bad.status, bad.accent, bad.backdrop, bad.links);
            RAISE EXCEPTION 'fail: % was accepted', bad.name;
        EXCEPTION WHEN check_violation THEN NULL;
        END;
    END LOOP;
END $$;

DO $$
BEGIN
    IF has_table_privilege('anon', 'profile.appearance', 'SELECT')
       OR has_table_privilege('authenticated', 'profile.appearance', 'INSERT')
       OR has_function_privilege('authenticated', 'profile.service_set_appearance(uuid, text, text, text, text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: a client role can reach profile.appearance';
    END IF;
    IF has_function_privilege('anon', 'profile.appearance_text_ok(text, integer)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'profile.appearance_handle_ok(text, text)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'profile.appearance_link_ok(jsonb)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'profile.appearance_links_valid(jsonb)', 'EXECUTE')
       OR has_function_privilege('anon', 'profile.appearance_json(profile.appearance)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: a client role can call a profile.appearance helper';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regclass('profile.appearance') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: profile.appearance survived the down migration';
    END IF;
    IF to_regprocedure('profile.service_set_appearance(uuid, text, text, text, text, text, jsonb)') IS NOT NULL
       OR to_regprocedure('profile.service_get_appearance(uuid)') IS NOT NULL
       OR to_regprocedure('profile.appearance_links_valid(jsonb)') IS NOT NULL
       OR to_regprocedure('profile.appearance_text_ok(text, integer)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a profile.appearance function survived the down migration';
    END IF;
END $$;

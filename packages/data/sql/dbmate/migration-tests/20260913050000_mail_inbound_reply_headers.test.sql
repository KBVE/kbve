-- Companion test fixtures for 20260913050000_mail_inbound_reply_headers.
-- Run via: ./test-migration.sh 20260913050000_mail_inbound_reply_headers

-- SEED

DELETE FROM mail.messages
 WHERE user_id = 'b0000000-0000-4000-8000-000000000041';

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000041')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000041', 'hdrtest-ivy')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

-- Mail delivered the way stalwart_ingest used to write it: headers kept,
-- message_id and in_reply_to both NULL. This is the shape of the rows already
-- sitting in production.
INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, headers, received_at)
VALUES
    ('e0000000-0000-4000-8000-000000000001',
     'b0000000-0000-4000-8000-000000000041', 'smtp', 'in', 'friend@gmail.com', 'ivy@herbmail.com',
     'Hey mate', 'first',
     '[["Message-ID","<aaa@mail.gmail.com>"],["Subject","Hey mate"]]'::jsonb,
     now() - interval '3 hours'),

    ('e0000000-0000-4000-8000-000000000002',
     'b0000000-0000-4000-8000-000000000041', 'smtp', 'in', 'friend@gmail.com', 'ivy@herbmail.com',
     'Re: Hey mate', 'second',
     '[["Message-ID","<bbb@mail.gmail.com>"],["In-Reply-To","<aaa@mail.gmail.com>"]]'::jsonb,
     now() - interval '2 hours'),

    -- No In-Reply-To, only References: the last entry is the parent.
    ('e0000000-0000-4000-8000-000000000003',
     'b0000000-0000-4000-8000-000000000041', 'smtp', 'in', 'friend@gmail.com', 'ivy@herbmail.com',
     'Re: Hey mate', 'third',
     '[["Message-ID","<ccc@mail.gmail.com>"],["References","<aaa@mail.gmail.com> <bbb@mail.gmail.com>"]]'::jsonb,
     now() - interval '1 hour'),

    -- A malformed id must be refused rather than stored and joined on.
    ('e0000000-0000-4000-8000-000000000004',
     'b0000000-0000-4000-8000-000000000041', 'smtp', 'in', 'other@gmail.com', 'ivy@herbmail.com',
     'junk', 'fourth',
     '[["Message-ID","not a real id"],["In-Reply-To","<< broken >>"]]'::jsonb,
     now() - interval '30 minutes');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    ivy  constant uuid := 'b0000000-0000-4000-8000-000000000041';
    root constant uuid := 'e0000000-0000-4000-8000-000000000001';
    n    integer;
    v    text;
    tid  uuid;
    r    jsonb;
BEGIN
    -- Backfill recovered both headers from what was already stored.
    SELECT message_id INTO v FROM mail.messages WHERE id = root;
    IF v <> '<aaa@mail.gmail.com>' THEN
        RAISE EXCEPTION 'fail: message_id not recovered, got %', v;
    END IF;

    SELECT in_reply_to INTO v
      FROM mail.messages WHERE id = 'e0000000-0000-4000-8000-000000000002';
    IF v <> '<aaa@mail.gmail.com>' THEN
        RAISE EXCEPTION 'fail: in_reply_to not recovered, got %', v;
    END IF;

    -- References fallback picked the LAST id, which is the direct parent.
    SELECT in_reply_to INTO v
      FROM mail.messages WHERE id = 'e0000000-0000-4000-8000-000000000003';
    IF v <> '<bbb@mail.gmail.com>' THEN
        RAISE EXCEPTION 'fail: References fallback gave %, expected <bbb@mail.gmail.com>', v;
    END IF;

    -- Malformed ids are refused, not stored.
    SELECT message_id INTO v FROM mail.messages WHERE id = 'e0000000-0000-4000-8000-000000000004';
    IF v IS NOT NULL THEN
        RAISE EXCEPTION 'fail: malformed message_id stored as %', v;
    END IF;
    SELECT in_reply_to INTO v FROM mail.messages WHERE id = 'e0000000-0000-4000-8000-000000000004';
    IF v IS NOT NULL THEN
        RAISE EXCEPTION 'fail: malformed in_reply_to stored as %', v;
    END IF;

    -- The three linked messages regrouped onto one thread. This is the bug the
    -- user reported: four messages showing as four rows.
    SELECT count(DISTINCT thread_id) INTO n
      FROM mail.messages
     WHERE user_id = ivy
       AND id IN ('e0000000-0000-4000-8000-000000000001',
                  'e0000000-0000-4000-8000-000000000002',
                  'e0000000-0000-4000-8000-000000000003');
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: conversation still split across % threads', n;
    END IF;

    SELECT thread_id INTO tid FROM mail.messages WHERE id = root;
    IF tid <> root THEN
        RAISE EXCEPTION 'fail: thread rooted on %, expected the first message %', tid, root;
    END IF;

    -- The unrelated junk message keeps its own thread.
    SELECT thread_id INTO tid
      FROM mail.messages WHERE id = 'e0000000-0000-4000-8000-000000000004';
    IF tid = root THEN
        RAISE EXCEPTION 'fail: unrelated message joined the conversation';
    END IF;

    -- What the inbox actually renders: two rows, not four.
    r := public.herbmail_thread_list(ivy, 50, NULL, NULL, NULL);
    IF jsonb_array_length(r) <> 2 THEN
        RAISE EXCEPTION 'fail: inbox shows % rows, expected 2 (%)',
            jsonb_array_length(r), r;
    END IF;

    -- New deliveries carry the headers without any backfill.
    PERFORM public.stalwart_ingest(
        'friend@gmail.com',
        ARRAY['ivy@herbmail.com'],
        'Re: Hey mate',
        'fifth',
        '[["Message-ID","<ddd@mail.gmail.com>"],["In-Reply-To","<ccc@mail.gmail.com>"]]'::jsonb);

    SELECT message_id INTO v
      FROM mail.messages
     WHERE user_id = ivy AND body = 'fifth';
    IF v <> '<ddd@mail.gmail.com>' THEN
        RAISE EXCEPTION 'fail: ingest did not store message_id, got %', v;
    END IF;

    SELECT thread_id INTO tid
      FROM mail.messages
     WHERE user_id = ivy AND body = 'fifth';
    IF tid <> root THEN
        RAISE EXCEPTION 'fail: newly ingested reply landed on %, expected %', tid, root;
    END IF;

    -- Still two conversations after the new delivery joins an existing one.
    r := public.herbmail_thread_list(ivy, 50, NULL, NULL, NULL);
    IF jsonb_array_length(r) <> 2 THEN
        RAISE EXCEPTION 'fail: inbox shows % rows after ingest, expected 2',
            jsonb_array_length(r);
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    ivy constant uuid := 'b0000000-0000-4000-8000-000000000041';
    n   integer;
BEGIN
    SELECT count(*) INTO n
      FROM pg_proc p JOIN pg_namespace ns ON ns.oid = p.pronamespace
     WHERE ns.nspname = 'mail' AND p.proname = 'parent_message_id';
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: helper survived rollback';
    END IF;

    -- Recovered headers are data and must outlive the rollback.
    SELECT count(*) INTO n
      FROM mail.messages
     WHERE user_id = ivy AND message_id IS NOT NULL;
    IF n < 3 THEN
        RAISE EXCEPTION 'fail: rollback discarded recovered headers, % left', n;
    END IF;
END $$;

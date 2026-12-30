-- Companion test fixtures for 20260913100000_mail_subject_fallback_threading.
-- Run via: ./test-migration.sh 20260913100000_mail_subject_fallback_threading

-- SEED

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000061')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000061', 'subjtest-ora')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

DELETE FROM mail.messages
 WHERE user_id = 'b0000000-0000-4000-8000-000000000061';

-- Second mailbox, used by the ambiguity and transitivity checks.
INSERT INTO auth.users (id) VALUES ('b0000000-0000-4000-8000-0000000000a1')
ON CONFLICT (id) DO NOTHING;
INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-0000000000a1', 'audit-zed')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;
DELETE FROM mail.messages WHERE user_id = 'b0000000-0000-4000-8000-0000000000a1';

-- The exact production shape: an inbound opener, two replies sent before
-- message_id existed so they carry no in_reply_to, and an inbound reply
-- citing a parent that was never delivered here.
INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, message_id, in_reply_to, received_at)
VALUES
    ('e2000000-0000-4000-8000-000000000001',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'in', 'pal@gmail.com', 'ora@herbmail.com',
     'Project plan', 'one', '<p1@mail.gmail.com>', NULL, now() - interval '5 hours'),
    ('e2000000-0000-4000-8000-000000000002',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'out', 'ora@herbmail.com', 'pal@gmail.com',
     'Re: Project plan', 'two', '<o1@herbmail.com>', NULL, now() - interval '4 hours'),
    ('e2000000-0000-4000-8000-000000000003',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'in', 'pal@gmail.com', 'ora@herbmail.com',
     'Re: Project plan', 'three', '<p2@mail.gmail.com>', '<never-delivered@mail.gmail.com>',
     now() - interval '3 hours'),
    ('e2000000-0000-4000-8000-000000000004',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'out', 'ora@herbmail.com', 'pal@gmail.com',
     'RE: Project plan', 'four', '<o2@herbmail.com>', NULL, now() - interval '2 hours'),

    -- A different correspondent, same subject: must NOT merge.
    ('e2000000-0000-4000-8000-000000000005',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'in', 'stranger@example.com', 'ora@herbmail.com',
     'Project plan', 'other', '<s1@example.com>', NULL, now() - interval '90 minutes'),

    -- Same correspondent, empty subject twice: must NOT merge on emptiness.
    ('e2000000-0000-4000-8000-000000000006',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'in', 'pal@gmail.com', 'ora@herbmail.com',
     '', 'blank one', '<p9@mail.gmail.com>', NULL, now() - interval '80 minutes'),
    ('e2000000-0000-4000-8000-000000000007',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'in', 'pal@gmail.com', 'ora@herbmail.com',
     '', 'blank two', '<p10@mail.gmail.com>', NULL, now() - interval '70 minutes'),

    -- Same correspondent and subject but two years apart: outside the window.
    ('e2000000-0000-4000-8000-000000000008',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'in', 'pal@gmail.com', 'ora@herbmail.com',
     'Annual review', 'old', '<p20@mail.gmail.com>', NULL, now() - interval '2 years'),
    ('e2000000-0000-4000-8000-000000000009',
     'b0000000-0000-4000-8000-000000000061', 'smtp', 'in', 'pal@gmail.com', 'ora@herbmail.com',
     'Annual review', 'new', '<p21@mail.gmail.com>', NULL, now() - interval '30 minutes');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    ora  constant uuid := 'b0000000-0000-4000-8000-000000000061';
    root constant uuid := 'e2000000-0000-4000-8000-000000000001';
    n    integer;
    tid  uuid;
BEGIN
    IF mail.normalized_subject('RE: Re: Fwd:  Project  plan') <> 'project plan' THEN
        RAISE EXCEPTION 'fail: subject normalization gave %L',
            mail.normalized_subject('RE: Re: Fwd:  Project  plan');
    END IF;
    IF mail.peer_addr('out', 'ora@herbmail.com', 'PAL@gmail.com') <> 'pal@gmail.com' THEN
        RAISE EXCEPTION 'fail: peer_addr wrong for outbound';
    END IF;

    -- The reported bug: four messages, one conversation.
    SELECT count(DISTINCT thread_id) INTO n
      FROM mail.messages
     WHERE user_id = ora AND id IN (
        'e2000000-0000-4000-8000-000000000001','e2000000-0000-4000-8000-000000000002',
        'e2000000-0000-4000-8000-000000000003','e2000000-0000-4000-8000-000000000004');
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: conversation still split across % threads', n;
    END IF;

    SELECT thread_id INTO tid FROM mail.messages WHERE id = root;
    IF tid <> root THEN
        RAISE EXCEPTION 'fail: merged thread rooted on %, expected the earliest message', tid;
    END IF;

    -- A different correspondent with the same subject stays separate.
    SELECT thread_id INTO tid
      FROM mail.messages WHERE id = 'e2000000-0000-4000-8000-000000000005';
    IF tid = root THEN
        RAISE EXCEPTION 'fail: a stranger with the same subject was merged in';
    END IF;

    -- Empty subjects are not an identity.
    SELECT count(DISTINCT thread_id) INTO n
      FROM mail.messages
     WHERE id IN ('e2000000-0000-4000-8000-000000000006','e2000000-0000-4000-8000-000000000007');
    IF n <> 2 THEN
        RAISE EXCEPTION 'fail: blank-subject messages merged into % thread(s)', n;
    END IF;

    -- Two years apart is not one conversation.
    SELECT count(DISTINCT thread_id) INTO n
      FROM mail.messages
     WHERE id IN ('e2000000-0000-4000-8000-000000000008','e2000000-0000-4000-8000-000000000009');
    IF n <> 2 THEN
        RAISE EXCEPTION 'fail: messages two years apart merged';
    END IF;

    -- A new reply lands on the existing thread through the trigger, with no
    -- in_reply_to at all.
    INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, message_id, received_at)
    VALUES ('e2000000-0000-4000-8000-00000000000f', ora, 'smtp', 'out',
            'ora@herbmail.com', 'pal@gmail.com', 'Re: Project plan', 'five',
            '<o3@herbmail.com>', now());
    SELECT thread_id INTO tid
      FROM mail.messages WHERE id = 'e2000000-0000-4000-8000-00000000000f';
    IF tid <> root THEN
        RAISE EXCEPTION 'fail: new headerless reply landed on %, expected %', tid, root;
    END IF;

    -- Headers still win when they resolve: an explicit in_reply_to to the
    -- stranger's message must not be overridden by the subject.
    INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, message_id, in_reply_to, received_at)
    VALUES ('e2000000-0000-4000-8000-00000000001f', ora, 'smtp', 'out',
            'ora@herbmail.com', 'stranger@example.com', 'Re: Project plan', 'six',
            '<o4@herbmail.com>', '<s1@example.com>', now());
    SELECT thread_id INTO tid
      FROM mail.messages WHERE id = 'e2000000-0000-4000-8000-00000000001f';
    IF tid = root THEN
        RAISE EXCEPTION 'fail: subject fallback overrode a resolving in_reply_to';
    END IF;

    n := jsonb_array_length(public.herbmail_thread_list(ora, 50, NULL, NULL, NULL));
    IF n <> 6 THEN
        RAISE EXCEPTION 'fail: inbox shows % threads, expected 6', n;
    END IF;
END $$;

-- Two shapes the first version of the repair got wrong. Both need thread_id
-- set by UPDATE, because the BEFORE INSERT trigger would otherwise group the
-- rows itself and there would be nothing left to repair.
DO $$
DECLARE
    zed constant uuid := 'b0000000-0000-4000-8000-0000000000a1';
    n   integer;
    t1  uuid;
    t2  uuid;
BEGIN
    DELETE FROM mail.messages WHERE user_id = zed;

    INSERT INTO mail.messages (id,user_id,via,direction,from_addr,to_addr,subject,body,message_id,received_at) VALUES
     ('aa000000-0000-4000-8000-00000000000c',zed,'smtp','in','x@a.com','zed@herbmail.com','Alpha','C','<xc@a.com>',now()-interval '10 hours'),
     ('aa000000-0000-4000-8000-00000000000d',zed,'smtp','in','y@b.com','zed@herbmail.com','Beta','D','<yd@b.com>',now()-interval '9 hours'),
     ('aa000000-0000-4000-8000-000000000001',zed,'smtp','in','x@a.com','zed@herbmail.com','Alpha','A','<x1@a.com>',now()-interval '8 hours'),
     ('aa000000-0000-4000-8000-000000000002',zed,'smtp','in','y@b.com','zed@herbmail.com','Beta','B','<y1@b.com>',now()-interval '7 hours');

    -- A and B share one thread but sit in different subject groups, so each
    -- group elects a different root and both claim that thread. The first
    -- version produced two mappings for it and let the planner choose.
    UPDATE mail.messages SET thread_id = id
     WHERE id IN ('aa000000-0000-4000-8000-00000000000c','aa000000-0000-4000-8000-00000000000d');
    UPDATE mail.messages SET thread_id = 'aa000000-0000-4000-8000-000000000001'
     WHERE id IN ('aa000000-0000-4000-8000-000000000001','aa000000-0000-4000-8000-000000000002');

    PERFORM mail.repair_subject_threads();

    -- Transitive: C-A and D-B are linked through the shared thread, so all
    -- four belong to one component.
    SELECT count(DISTINCT thread_id) INTO n FROM mail.messages WHERE user_id = zed;
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: ambiguous merge left % threads, expected 1', n;
    END IF;

    -- The component keeps the thread whose first message is oldest.
    SELECT DISTINCT thread_id INTO t1 FROM mail.messages WHERE user_id = zed;
    IF t1 <> 'aa000000-0000-4000-8000-00000000000c' THEN
        RAISE EXCEPTION 'fail: component kept %, expected the oldest thread', t1;
    END IF;

    -- Running it again changes nothing.
    PERFORM mail.repair_subject_threads();
    SELECT DISTINCT thread_id INTO t2 FROM mail.messages WHERE user_id = zed;
    IF t2 <> t1 THEN
        RAISE EXCEPTION 'fail: repair is not idempotent, % then %', t1, t2;
    END IF;

    DELETE FROM mail.messages WHERE user_id = zed;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    n integer;
BEGIN
    SELECT count(*) INTO n
      FROM pg_proc p JOIN pg_namespace ns ON ns.oid = p.pronamespace
     WHERE ns.nspname = 'mail' AND p.proname IN ('normalized_subject','peer_addr');
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: fallback helpers survived rollback';
    END IF;
END $$;

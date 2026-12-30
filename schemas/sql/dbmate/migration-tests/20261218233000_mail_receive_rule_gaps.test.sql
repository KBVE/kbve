-- Companion test fixtures for 20261218233000_mail_receive_rule_gaps.
-- Run via: ./test-migration.sh 20261218233000_mail_receive_rule_gaps

-- SEED

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000403')
ON CONFLICT (id) DO NOTHING;

DELETE FROM mail.receive_rules WHERE user_id = 'b0000000-0000-4000-8000-000000000403';

-- ASSERT_AFTER_UP

DO $$
DECLARE
    me constant uuid := 'b0000000-0000-4000-8000-000000000403';
    v  text;
BEGIN
    INSERT INTO mail.receive_rules (user_id, action, pattern)
    VALUES (me, 'block', 'spam.example'), (me, 'block', 'bob@x.example');

    -- 1. A domain block reads what follows any @ outside quotes.
    FOREACH v IN ARRAY ARRAY['"sales@east"@spam.example', '"sales@east"@mx.spam.example',
                             'a@spam.example', 'a@mx.spam.example',
                             'a@spam.example@clean.example', 'a@clean.example@spam.example',
                             'a@b@mx.spam.example@clean.example',
                             '"a@b"@spam.example@clean.example'] LOOP
        IF NOT mail.receive_blocked(me, 'ok@other.example', v, false) THEN
            RAISE EXCEPTION 'fail: From: % got past the block', v;
        END IF;
        IF NOT mail.receive_blocked(me, v, 'ok@other.example', false) THEN
            RAISE EXCEPTION 'fail: envelope % got past the block', v;
        END IF;
    END LOOP;
    IF mail.receive_blocked(me, 'a@notspam.example', '"a@spam.example"@clean.example', false)
       OR mail.receive_blocked(me, '"a@spam.example"@clean.example', '"a\"@spam.example"@clean.example', false)
       OR mail.receive_blocked(me, '', 'a@spam.example.clean.example', false) THEN
        RAISE EXCEPTION 'fail: a domain block matched a lookalike or a local part';
    END IF;

    -- 2. A comma inside quotes is part of the author, and one outside still splits.
    FOREACH v IN ARRAY ARRAY['"bob@spam.example,team"@clean.example',
                             '"x,bob@x.example,y"@clean.example',
                             '"a\",bob@spam.example,b"@clean.example,c@clean.example'] LOOP
        IF mail.receive_blocked(me, 'ok@other.example', v, false) THEN
            RAISE EXCEPTION 'fail: % was blocked for its local part', v;
        END IF;
    END LOOP;
    FOREACH v IN ARRAY ARRAY['"a,b"@clean.example,c@spam.example',
                             'c@spam.example,"a,b"@clean.example',
                             'a@clean.example, bob@x.example ,c@clean.example',
                             'a"@clean.example,b@spam.example,c"@clean.example',
                             '"a@clean.example,b@spam.example'] LOOP
        IF NOT mail.receive_blocked(me, 'ok@other.example', v, false) THEN
            RAISE EXCEPTION 'fail: a blocked author in % got through', v;
        END IF;
    END LOOP;
    IF mail.receive_blocked(me, 'ok@other.example', NULL, false)
       OR mail.receive_blocked(me, 'ok@other.example', '', false) THEN
        RAISE EXCEPTION 'fail: a missing From: was blocked';
    END IF;

    -- 3. An allow rule reads the domain DKIM aligned with.
    DELETE FROM mail.receive_rules WHERE user_id = me;
    INSERT INTO mail.receive_rules (user_id, action, pattern) VALUES (me, 'allow', 'friend.example');
    IF NOT mail.receive_blocked(me, 'a@evil.example', 'a@friend.example@evil.example', true) THEN
        RAISE EXCEPTION 'fail: an allow rule trusted a domain that is not the last';
    END IF;
    IF mail.receive_blocked(me, 'a@evil.example', 'a@evil.example@friend.example', true)
       OR mail.receive_blocked(me, 'a@friend.example', '"a@b,c"@friend.example', true) THEN
        RAISE EXCEPTION 'fail: an allowed quoted author was blocked';
    END IF;

    DELETE FROM mail.receive_rules WHERE user_id = me;
    INSERT INTO mail.receive_rules (user_id, action, pattern)
    SELECT me, 'block', 'd' || g || '.example' FROM generate_series(1, 499) AS g;
END;
$$;

-- 4. Two calls at 499 rules leave 500: the second waits, then is refused.
CREATE EXTENSION IF NOT EXISTS dblink SCHEMA extensions;

DO $$
DECLARE
    me     constant uuid := 'b0000000-0000-4000-8000-000000000403';
    v_conn text := format('host=127.0.0.1 port=5432 dbname=%s user=postgres password=postgres', current_database());
    v_err  text;
    c      text;
BEGIN
    FOREACH c IN ARRAY ARRAY['rule_a', 'rule_b'] LOOP
        PERFORM extensions.dblink_connect(c, v_conn);
        PERFORM * FROM extensions.dblink(c, format(
            'SELECT set_config(''request.jwt.claim.sub'', %L, false), set_config(''request.jwt.claims'', %L, false)',
            me, jsonb_build_object('sub', me))) AS r(a text, b text);
        PERFORM extensions.dblink_exec(c, 'SET ROLE authenticated');
    END LOOP;
    PERFORM extensions.dblink_exec('rule_a', 'BEGIN');
    PERFORM * FROM extensions.dblink('rule_a',
        $q$SELECT public.herbmail_receive_rule_set('block', 'a.race.example')::text$q$) AS r(j text);
    PERFORM extensions.dblink_send_query('rule_b',
        $q$SELECT public.herbmail_receive_rule_set('block', 'b.race.example')::text$q$);
    PERFORM pg_sleep(0.5);
    IF extensions.dblink_is_busy('rule_b') = 0 THEN
        RAISE EXCEPTION 'fail: the second rule did not wait for the first';
    END IF;
    PERFORM extensions.dblink_exec('rule_a', 'COMMIT');
    BEGIN
        PERFORM * FROM extensions.dblink_get_result('rule_b') AS r(j text);
    EXCEPTION WHEN OTHERS THEN
        v_err := SQLERRM;
    END;
    -- 5. A snapshot older than the lock would miscount, so such a call is refused.
    FOREACH c IN ARRAY ARRAY['REPEATABLE READ', 'SERIALIZABLE'] LOOP
        PERFORM extensions.dblink_exec('rule_a', 'BEGIN ISOLATION LEVEL ' || c);
        BEGIN
            PERFORM * FROM extensions.dblink('rule_a',
                $q$SELECT public.herbmail_receive_rule_set('block', 'd1.example')::text$q$) AS r(j text);
            RAISE EXCEPTION 'fail: a rule was set under %', c;
        EXCEPTION WHEN invalid_transaction_state THEN
            NULL;
        END;
        PERFORM extensions.dblink_exec('rule_a', 'ROLLBACK');
    END LOOP;
    PERFORM extensions.dblink_disconnect('rule_a');
    PERFORM extensions.dblink_disconnect('rule_b');
    IF v_err IS DISTINCT FROM 'too_many_rules' THEN
        RAISE EXCEPTION 'fail: the 501st rule got % instead of too_many_rules', v_err;
    END IF;
    IF (SELECT count(*) FROM mail.receive_rules WHERE user_id = me) <> 500 THEN
        RAISE EXCEPTION 'fail: two calls at 499 rules did not leave 500';
    END IF;
END;
$$;

DELETE FROM mail.receive_rules WHERE user_id = 'b0000000-0000-4000-8000-000000000403';

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('mail.split_authors(text)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: split_authors survived rollback';
    END IF;
    IF mail.receive_blocked('b0000000-0000-4000-8000-000000000403', 'a@b.example', 'a@b.example', false) THEN
        RAISE EXCEPTION 'fail: receive_blocked does not run after rollback';
    END IF;
END;
$$;

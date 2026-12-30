-- A high-value threshold on its own takes an aal2 session to set or clear.

-- SEED
INSERT INTO auth.users (id) VALUES
    ('a1360000-0000-4000-8000-000000000060')
ON CONFLICT DO NOTHING;

INSERT INTO inventory.account_security (account, high_value_khash_threshold)
SELECT id, 500 FROM wallet.account
 WHERE user_id = 'a1360000-0000-4000-8000-000000000060'
ON CONFLICT (account) DO UPDATE
   SET high_value_khash_threshold = 500,
       require_2fa_for_withdraw = false,
       require_2fa_for_listing = false;

-- ASSERT_AFTER_UP
DO $$
DECLARE
    v_account UUID;
    v_step    TEXT;
    v_to      BIGINT;
BEGIN
    SELECT id INTO v_account FROM wallet.account
     WHERE user_id = 'a1360000-0000-4000-8000-000000000060';

    PERFORM set_config('request.jwt.claims',
        '{"sub":"a1360000-0000-4000-8000-000000000060","role":"authenticated","aal":"aal1"}', true);
    BEGIN
        PERFORM public.proxy_inventory_set_security_policy(false, false, 0);
        RAISE EXCEPTION 'fail: an aal1 session cleared the threshold';
    EXCEPTION WHEN SQLSTATE 'INV30' THEN NULL;
    END;
    IF (SELECT high_value_khash_threshold FROM inventory.account_security WHERE account = v_account) <> 500 THEN
        RAISE EXCEPTION 'fail: the threshold moved';
    END IF;

    PERFORM set_config('request.jwt.claims',
        '{"sub":"a1360000-0000-4000-8000-000000000060","role":"authenticated","aal":"aal2"}', true);
    PERFORM public.proxy_inventory_set_security_policy(false, false, 0);

    PERFORM set_config('request.jwt.claims',
        '{"sub":"a1360000-0000-4000-8000-000000000060","role":"authenticated","aal":"aal1"}', true);
    BEGIN
        PERFORM public.proxy_inventory_set_security_policy(false, false, 9);
        RAISE EXCEPTION 'fail: an aal1 session set a threshold it could not clear';
    EXCEPTION WHEN SQLSTATE 'INV30' THEN NULL;
    END;
    -- Nothing protected and nothing asked for: no second factor.
    PERFORM public.proxy_inventory_set_security_policy(false, false, 0);

    UPDATE inventory.account_security SET high_value_khash_threshold = 500 WHERE account = v_account;
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
BEGIN
    PERFORM set_config('request.jwt.claims',
        '{"sub":"a1360000-0000-4000-8000-000000000060","role":"authenticated","aal":"aal1"}', true);
    PERFORM public.proxy_inventory_set_security_policy(false, false, 0);
END;
$$;

-- Companion test fixtures for 20261119150000_store_refund_twin_update_policy.
-- Run via: ./test-migration.sh 20261119150000_store_refund_twin_update_policy
--
-- After up: refunding a physical order that minted a twin consumes the twin.
-- After down: the same refund fails 55006 again, as it did before the fix.

-- SEED
DROP TABLE IF EXISTS public.__store_refund_twin_fixture;
CREATE TABLE public.__store_refund_twin_fixture (
    role    TEXT PRIMARY KEY,
    user_id UUID NOT NULL
);
INSERT INTO public.__store_refund_twin_fixture (role, user_id) VALUES
    ('after_up', gen_random_uuid()),
    ('after_down', gen_random_uuid());
INSERT INTO auth.users (id) SELECT user_id FROM public.__store_refund_twin_fixture;

INSERT INTO store.product (slug, title, price, currency, fulfillment)
VALUES ('test-refund-twin', 'Refund Twin', 0, 'credits', 'both')
ON CONFLICT (slug) DO NOTHING;
INSERT INTO store.product_variant (product_id, sku, price)
SELECT product_id, 'SKU-REFUND-TWIN', 10 FROM store.product WHERE slug = 'test-refund-twin'
ON CONFLICT (sku) DO NOTHING;

DO $$
DECLARE
    v_account UUID;
BEGIN
    FOR v_account IN
        SELECT a.id FROM wallet.account a
          JOIN public.__store_refund_twin_fixture f ON f.user_id = a.user_id
    LOOP
        PERFORM wallet.service_credit(
            v_account, 'credits'::wallet.currency_kind, 1000,
            'reward'::wallet.source_kind, 'store-refund-twin-test funding',
            NULL, NULL, gen_random_uuid());
    END LOOP;
END;
$$;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_acct  UUID;
    v_order BIGINT;
    v_twin  UUID;
    v_state TEXT;
BEGIN
    SELECT a.id INTO v_acct FROM wallet.account a
      JOIN public.__store_refund_twin_fixture f ON f.user_id = a.user_id
     WHERE f.role = 'after_up';

    v_order := store.service_buy_physical(
        v_acct,
        (SELECT variant_id FROM store.product_variant WHERE sku = 'SKU-REFUND-TWIN'),
        1, jsonb_build_object('name','R','line1','1 St','city','X','postal_code','1','country','US'),
        gen_random_uuid());
    SELECT twin_item_id INTO v_twin FROM store.order WHERE order_id = v_order;
    IF v_twin IS NULL THEN
        RAISE EXCEPTION 'fail: the order minted no twin to refund';
    END IF;

    PERFORM store.service_refund_order(v_order, 'refund twin test');
    SELECT state INTO v_state FROM inventory.item WHERE id = v_twin;
    IF v_state <> 'consumed' THEN
        RAISE EXCEPTION 'fail: refund did not consume the twin (state=%)', v_state;
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    v_acct  UUID;
    v_order BIGINT;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_policies
                WHERE schemaname = 'inventory' AND tablename = 'item'
                  AND policyname = 'store_api_owner_updates') THEN
        RAISE EXCEPTION 'fail: down left the update policy behind';
    END IF;

    SELECT a.id INTO v_acct FROM wallet.account a
      JOIN public.__store_refund_twin_fixture f ON f.user_id = a.user_id
     WHERE f.role = 'after_down';

    v_order := store.service_buy_physical(
        v_acct,
        (SELECT variant_id FROM store.product_variant WHERE sku = 'SKU-REFUND-TWIN'),
        1, jsonb_build_object('name','R','line1','1 St','city','X','postal_code','1','country','US'),
        gen_random_uuid());
    BEGIN
        PERFORM store.service_refund_order(v_order, 'refund twin test');
        RAISE EXCEPTION 'fail: down still lets the twin refund through';
    EXCEPTION WHEN SQLSTATE '55006' THEN
        NULL;
    END;
END;
$$;

DROP TABLE IF EXISTS public.__store_refund_twin_fixture;

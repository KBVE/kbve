-- Companion test fixtures for 20261204011604_public_proxies_server_only.
-- Run via: ./test-migration.sh 20261204011604_public_proxies_server_only

-- SEED
SELECT 1;

-- ASSERT_AFTER_UP
DO $$
DECLARE
    fn text;
BEGIN
    FOREACH fn IN ARRAY ARRAY[
        'public.proxy_wallet_get_balance_readonly()',
        'public.proxy_wallet_list_coupons()',
        'public.proxy_wallet_list_coupons_readonly(integer, timestamptz, bigint)',
        'public.proxy_wallet_redeem_coupon(bigint, uuid)',
        'public.proxy_market_list_active_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_listing_detail_readonly(bigint)',
        'public.proxy_market_my_listings_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_my_bids_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_place_bid(bigint, bigint, uuid)',
        'public.proxy_market_buy_now(bigint, uuid)',
        'public.proxy_market_cancel_listing(bigint, text)',
        'public.proxy_market_create_listing(jsonb, bigint, bigint, timestamptz, uuid)',
        'public.proxy_market_create_listing_with_item(uuid, bigint, bigint, bigint, timestamptz, uuid)',
        'public.proxy_store_catalog_readonly(integer, timestamptz, uuid)',
        'public.proxy_store_product_detail_readonly(text)',
        'public.proxy_store_my_entitlements_readonly()',
        'public.proxy_store_my_orders_readonly(integer, timestamptz, bigint)',
        'public.proxy_store_my_purchases_readonly(integer, timestamptz, bigint)',
        'public.proxy_store_buy(text, uuid)',
        'public.proxy_store_buy_physical(uuid, bigint, jsonb, uuid)',
        'public.proxy_inventory_list_held(integer, timestamptz, uuid)',
        'public.proxy_inventory_list_pending(integer, timestamptz, bigint)',
        'public.proxy_inventory_request_withdraw(uuid, bigint, text, uuid)',
        'public.proxy_inventory_get_security_policy()',
        'public.proxy_inventory_set_security_policy(boolean, boolean, bigint)',
        'public.proxy_list_schematics(text)',
        'public.proxy_list_vacant_lots(text, integer, integer, integer, text)',
        'public.proxy_list_my_active_lots(text, integer, integer, integer, text)',
        'public.proxy_list_my_transitional_lots(text, integer, integer, integer, text)',
        'public.proxy_list_lots_in_viewport(text, integer, integer, integer, integer, smallint, integer)',
        'public.proxy_list_lots_public(text, smallint, boolean, integer, integer, text, integer, integer, text)',
        'public.proxy_purchase_lot(text, uuid)',
        'public.proxy_queue_build_on_lot(text, text, uuid)',
        'public.proxy_queue_demolish_lot(text, uuid)'
    ] LOOP
        IF has_function_privilege('anon', fn::regprocedure, 'EXECUTE')
           OR has_function_privilege('authenticated', fn::regprocedure, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % still executable by a client role', fn;
        END IF;
        IF NOT has_function_privilege((SELECT proowner::regrole::text FROM pg_proc WHERE oid = fn::regprocedure), fn::regprocedure, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % owner lost EXECUTE', fn;
        END IF;
    END LOOP;
    IF NOT has_function_privilege('authenticated', 'public.proxy_wallet_get_balance()', 'EXECUTE')
       OR NOT has_function_privilege('authenticated', 'public.staff_permissions()', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: a kept client RPC lost EXECUTE';
    END IF;
    IF NOT has_function_privilege('service_role', 'public.proxy_market_buy_now(bigint, uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role lost EXECUTE';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN
DO $$
DECLARE
    fn text;
BEGIN
    FOREACH fn IN ARRAY ARRAY[
        'public.proxy_wallet_get_balance_readonly()',
        'public.proxy_wallet_list_coupons()',
        'public.proxy_wallet_list_coupons_readonly(integer, timestamptz, bigint)',
        'public.proxy_wallet_redeem_coupon(bigint, uuid)',
        'public.proxy_market_list_active_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_listing_detail_readonly(bigint)',
        'public.proxy_market_my_listings_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_my_bids_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_place_bid(bigint, bigint, uuid)',
        'public.proxy_market_buy_now(bigint, uuid)',
        'public.proxy_market_cancel_listing(bigint, text)',
        'public.proxy_market_create_listing(jsonb, bigint, bigint, timestamptz, uuid)',
        'public.proxy_market_create_listing_with_item(uuid, bigint, bigint, bigint, timestamptz, uuid)',
        'public.proxy_store_catalog_readonly(integer, timestamptz, uuid)',
        'public.proxy_store_product_detail_readonly(text)',
        'public.proxy_store_my_entitlements_readonly()',
        'public.proxy_store_my_orders_readonly(integer, timestamptz, bigint)',
        'public.proxy_store_my_purchases_readonly(integer, timestamptz, bigint)',
        'public.proxy_store_buy(text, uuid)',
        'public.proxy_store_buy_physical(uuid, bigint, jsonb, uuid)',
        'public.proxy_inventory_list_held(integer, timestamptz, uuid)',
        'public.proxy_inventory_list_pending(integer, timestamptz, bigint)',
        'public.proxy_inventory_request_withdraw(uuid, bigint, text, uuid)',
        'public.proxy_inventory_get_security_policy()',
        'public.proxy_inventory_set_security_policy(boolean, boolean, bigint)',
        'public.proxy_list_schematics(text)',
        'public.proxy_list_vacant_lots(text, integer, integer, integer, text)',
        'public.proxy_list_my_active_lots(text, integer, integer, integer, text)',
        'public.proxy_list_my_transitional_lots(text, integer, integer, integer, text)',
        'public.proxy_list_lots_in_viewport(text, integer, integer, integer, integer, smallint, integer)',
        'public.proxy_list_lots_public(text, smallint, boolean, integer, integer, text, integer, integer, text)',
        'public.proxy_purchase_lot(text, uuid)',
        'public.proxy_queue_build_on_lot(text, text, uuid)',
        'public.proxy_queue_demolish_lot(text, uuid)'
    ] LOOP
        IF NOT has_function_privilege('authenticated', fn::regprocedure, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % not back for authenticated', fn;
        END IF;
    END LOOP;
    FOREACH fn IN ARRAY ARRAY[
        'public.proxy_market_list_active_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_listing_detail_readonly(bigint)',
        'public.proxy_store_catalog_readonly(integer, timestamptz, uuid)',
        'public.proxy_store_product_detail_readonly(text)'
    ] LOOP
        IF NOT has_function_privilege('anon', fn::regprocedure, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % not back for anon', fn;
        END IF;
    END LOOP;
END $$;

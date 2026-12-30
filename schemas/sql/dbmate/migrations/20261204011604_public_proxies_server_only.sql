-- migrate:up

-- Server-only definer proxies: their callers are wallet and kbve over direct SQL as
-- postgres, and nothing calls them through PostgREST, so clients lose EXECUTE.
-- service_role and the owners keep theirs.
DO $mig$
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
        EXECUTE format('REVOKE EXECUTE ON FUNCTION %s FROM PUBLIC, anon, authenticated', fn::regprocedure);
    END LOOP;
END
$mig$;

-- migrate:down

DO $mig$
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
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO authenticated', fn::regprocedure);
    END LOOP;
END
$mig$;

DO $mig$
DECLARE
    fn text;
BEGIN
    FOREACH fn IN ARRAY ARRAY[
        'public.proxy_market_list_active_readonly(integer, timestamptz, bigint)',
        'public.proxy_market_listing_detail_readonly(bigint)',
        'public.proxy_store_catalog_readonly(integer, timestamptz, uuid)',
        'public.proxy_store_product_detail_readonly(text)'
    ] LOOP
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO anon', fn::regprocedure);
    END LOOP;
END
$mig$;

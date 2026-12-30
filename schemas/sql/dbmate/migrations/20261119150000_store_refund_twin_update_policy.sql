-- migrate:up

-- Round 4 of docs/plans/sql-migration-audit: 20261113060000 turned RLS on for
-- inventory.item with SELECT and INSERT policies for store_api_owner but none
-- for UPDATE. service_refund_order locks the twin FOR UPDATE, which RLS
-- filters through UPDATE policies, so the twin was never found and every
-- refund of an order with a twin raised 55006. The column grant already
-- limits the owner to state and updated_at; the policy keeps it to the
-- store's own rows.
DO $$
BEGIN
    IF to_regclass('inventory.item') IS NOT NULL THEN
        DROP POLICY IF EXISTS store_api_owner_updates ON inventory.item;
        CREATE POLICY store_api_owner_updates ON inventory.item
            FOR UPDATE TO store_api_owner
            USING (kind = 'store_product')
            WITH CHECK (kind = 'store_product');
    END IF;
END;
$$;

-- migrate:down

DO $$
BEGIN
    IF to_regclass('inventory.item') IS NOT NULL THEN
        DROP POLICY IF EXISTS store_api_owner_updates ON inventory.item;
    END IF;
END;
$$;

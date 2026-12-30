-- migrate:up

-- One listing whose settle raises is skipped and logged, not left to abort
-- the whole sweep (#136 item 10).
CREATE OR REPLACE FUNCTION wallet.service_expire_listings(
    p_limit INTEGER DEFAULT 100
)
RETURNS TABLE (total BIGINT, settled BIGINT, expired BIGINT)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_now             TIMESTAMPTZ := transaction_timestamp();
    v_listing_id      BIGINT;
    v_current_bid_id  BIGINT;
    v_seller          UUID;
    v_item_id         UUID;
    v_total           BIGINT := 0;
    v_settled         BIGINT := 0;
    v_expired         BIGINT := 0;
    v_skipped         BIGINT := 0;
    v_limit           INTEGER := LEAST(GREATEST(COALESCE(p_limit, 100), 1), 1000);
BEGIN
    PERFORM set_config('lock_timeout', '2s', true);
    PERFORM set_config('statement_timeout', '30s', true);

    IF NOT pg_try_advisory_xact_lock(
        hashtextextended('wallet.service_expire_listings', 0)
    ) THEN
        total := 0; settled := 0; expired := 0;
        RETURN NEXT;
        RETURN;
    END IF;

    FOR v_listing_id, v_current_bid_id, v_seller, v_item_id IN
        SELECT id, current_bid_id, seller_account, item_id
          FROM wallet.listing
         WHERE status = 'active'
           AND currency = 'khash'::wallet.currency_kind
           AND expires_at <= v_now
         ORDER BY expires_at, id
         LIMIT v_limit
         FOR UPDATE SKIP LOCKED
    LOOP
        BEGIN
            IF v_current_bid_id IS NOT NULL THEN
                PERFORM wallet.service_settle_listing(
                    v_listing_id, v_current_bid_id, 'expired_with_bid'
                );
                v_settled := v_settled + 1;
            ELSE
                IF v_item_id IS NOT NULL THEN
                    PERFORM inventory.service_listing_unlock(
                        v_seller, v_item_id, v_listing_id, 'listing_expired_no_bids'
                    );
                END IF;

                DECLARE
                    v_updated_listing_id BIGINT;
                BEGIN
                    UPDATE wallet.listing
                       SET status = 'expired',
                           settled_at = v_now,
                           buyer_account = NULL,
                           current_bid = NULL,
                           current_bid_account = NULL,
                           current_bid_id = NULL
                     WHERE id = v_listing_id
                       AND status = 'active'
                    RETURNING id INTO v_updated_listing_id;
                    IF v_updated_listing_id IS NULL THEN
                        RAISE EXCEPTION 'listing % no longer active at expire update', v_listing_id
                            USING ERRCODE = 'P1002';
                    END IF;
                END;

                v_expired := v_expired + 1;
            END IF;
            v_total := v_total + 1;
        EXCEPTION WHEN OTHERS THEN
            v_skipped := v_skipped + 1;
            RAISE WARNING 'expire sweep skipped listing %: % %', v_listing_id, SQLSTATE, SQLERRM;
            INSERT INTO wallet.audit_log (action, target_type, target_id, metadata)
            VALUES (
                'marketplace.expire_skip', 'listing', v_listing_id::TEXT,
                jsonb_build_object(
                    'sqlstate', SQLSTATE,
                    'message', SQLERRM,
                    'current_bid_id', v_current_bid_id,
                    'inventory_item_id', v_item_id,
                    'swept_at', v_now
                )
            );
        END;
    END LOOP;

    IF v_total > 0 OR v_skipped > 0 THEN
        INSERT INTO wallet.audit_log (action, target_type, target_id, metadata)
        VALUES (
            'marketplace.expire_sweep', 'listing', 'batch',
            jsonb_build_object(
                'total', v_total,
                'settled', v_settled,
                'expired', v_expired,
                'skipped', v_skipped,
                'cutoff_at', v_now,
                'swept_at', v_now
            )
        );
    END IF;

    total := v_total;
    settled := v_settled;
    expired := v_expired;
    RETURN NEXT;
END;
$$;

COMMENT ON FUNCTION wallet.service_expire_listings(INTEGER) IS
    'SERVICE marketplace RPC. pg_cron-driven sweep of active KHASH listings past expires_at. Bid-bearing rows settle through service_settle_listing (inventory hand-off included). No-bid rows flip to expired and (Phase 6.1a) call inventory.service_listing_unlock to release the item back to the seller. Each listing runs in its own subtransaction: one that raises is rolled back, logged as marketplace.expire_skip, left active for the next sweep, and not counted in total. Bounded to p_limit (default 100, clamped [1, 1000]) — p_limit caps TRANSACTION SIZE not just perf, because each settled listing touches bids + ledger + balance + inventory.item + audit_log.';

NOTIFY pgrst, 'reload schema';

-- migrate:down

CREATE OR REPLACE FUNCTION wallet.service_expire_listings(
    p_limit INTEGER DEFAULT 100
)
RETURNS TABLE (total BIGINT, settled BIGINT, expired BIGINT)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_now             TIMESTAMPTZ := transaction_timestamp();
    v_listing_id      BIGINT;
    v_current_bid_id  BIGINT;
    v_seller          UUID;
    v_item_id         UUID;
    v_total           BIGINT := 0;
    v_settled         BIGINT := 0;
    v_expired         BIGINT := 0;
    v_limit           INTEGER := LEAST(GREATEST(COALESCE(p_limit, 100), 1), 1000);
BEGIN
    PERFORM set_config('lock_timeout', '2s', true);
    PERFORM set_config('statement_timeout', '30s', true);

    IF NOT pg_try_advisory_xact_lock(
        hashtextextended('wallet.service_expire_listings', 0)
    ) THEN
        total := 0; settled := 0; expired := 0;
        RETURN NEXT;
        RETURN;
    END IF;

    FOR v_listing_id, v_current_bid_id, v_seller, v_item_id IN
        SELECT id, current_bid_id, seller_account, item_id
          FROM wallet.listing
         WHERE status = 'active'
           AND currency = 'khash'::wallet.currency_kind
           AND expires_at <= v_now
         ORDER BY expires_at, id
         LIMIT v_limit
         FOR UPDATE SKIP LOCKED
    LOOP
        IF v_current_bid_id IS NOT NULL THEN
            PERFORM wallet.service_settle_listing(
                v_listing_id, v_current_bid_id, 'expired_with_bid'
            );
            v_settled := v_settled + 1;
        ELSE
            IF v_item_id IS NOT NULL THEN
                PERFORM inventory.service_listing_unlock(
                    v_seller, v_item_id, v_listing_id, 'listing_expired_no_bids'
                );
            END IF;

            DECLARE
                v_updated_listing_id BIGINT;
            BEGIN
                UPDATE wallet.listing
                   SET status = 'expired',
                       settled_at = v_now,
                       buyer_account = NULL,
                       current_bid = NULL,
                       current_bid_account = NULL,
                       current_bid_id = NULL
                 WHERE id = v_listing_id
                   AND status = 'active'
                RETURNING id INTO v_updated_listing_id;
                IF v_updated_listing_id IS NULL THEN
                    RAISE EXCEPTION 'listing % no longer active at expire update', v_listing_id
                        USING ERRCODE = 'P1002';
                END IF;
            END;

            v_expired := v_expired + 1;
        END IF;
        v_total := v_total + 1;
    END LOOP;

    IF v_total > 0 THEN
        INSERT INTO wallet.audit_log (action, target_type, target_id, metadata)
        VALUES (
            'marketplace.expire_sweep', 'listing', 'batch',
            jsonb_build_object(
                'total', v_total,
                'settled', v_settled,
                'expired', v_expired,
                'cutoff_at', v_now,
                'swept_at', v_now
            )
        );
    END IF;

    total := v_total;
    settled := v_settled;
    expired := v_expired;
    RETURN NEXT;
END;
$$;

COMMENT ON FUNCTION wallet.service_expire_listings(INTEGER) IS
    'SERVICE marketplace RPC. pg_cron-driven sweep of active KHASH listings past expires_at. Bid-bearing rows settle through service_settle_listing (inventory hand-off included). No-bid rows flip to expired and (Phase 6.1a) call inventory.service_listing_unlock to release the item back to the seller. Bounded to p_limit (default 100, clamped [1, 1000]) — p_limit caps TRANSACTION SIZE not just perf, because each settled listing touches bids + ledger + balance + inventory.item + audit_log.';

NOTIFY pgrst, 'reload schema';

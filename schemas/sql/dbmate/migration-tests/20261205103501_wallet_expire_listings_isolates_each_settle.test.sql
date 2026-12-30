-- One listing whose settle raises no longer stops the expire sweep.

-- SEED
INSERT INTO auth.users (id) VALUES
    ('a1360000-0000-4000-8000-000000000010')
ON CONFLICT DO NOTHING;

-- ASSERT_AFTER_UP

SELECT inventory.service_register_bridge_secret(
    'expire_isolation_test',
    'this-is-a-test-secret-that-is-long-enough-32',
    'expire isolation test bridge'
);

DO $$
DECLARE
    v_seller  UUID;
    v_secret  TEXT := 'this-is-a-test-secret-that-is-long-enough-32';
    v_req     BIGINT;
    v_payload TEXT;
    v_item    UUID;
    v_listing BIGINT;
    v_tag     TEXT;
BEGIN
    SELECT id INTO v_seller FROM wallet.account
     WHERE kind = 'user' AND user_id = 'a1360000-0000-4000-8000-000000000010';

    FOREACH v_tag IN ARRAY ARRAY['poison', 'good'] LOOP
        v_req := inventory.service_deposit_begin(
            v_seller, 'mc_item', 'expire_' || v_tag || '_' || gen_random_uuid()::text,
            1, '{}'::jsonb, 'expire_isolation_test', '{}'::jsonb, gen_random_uuid());
        v_payload := 'deposit:' || v_req::text || ':' || v_tag;
        v_item := inventory.service_deposit_settle(
            v_req,
            encode(extensions.digest(v_tag || '_' || gen_random_uuid()::text, 'sha256'), 'hex'),
            v_secret,
            encode(extensions.hmac(v_payload::bytea, v_secret::bytea, 'sha256'), 'hex'),
            encode(extensions.digest(v_payload, 'sha256'), 'hex'),
            v_payload);
        v_listing := wallet.service_create_listing_with_item(
            v_seller, v_item, NULL, 'khash'::wallet.currency_kind,
            500, NULL, now() + interval '1 hour', gen_random_uuid());
        PERFORM set_config('test.' || v_tag || '_item', v_item::text, false);
        PERFORM set_config('test.' || v_tag || '_listing', v_listing::text, false);
    END LOOP;

    -- The poisoned listing sorts first, so the good one runs after its failure.
    UPDATE wallet.listing
       SET created_at = now() - interval '3 hours',
           expires_at = now() - interval '2 seconds'
     WHERE id = current_setting('test.poison_listing')::bigint;
    UPDATE wallet.listing
       SET created_at = now() - interval '3 hours',
           expires_at = now() - interval '1 second'
     WHERE id = current_setting('test.good_listing')::bigint;

    UPDATE inventory.item SET state = 'consumed'
     WHERE id = current_setting('test.poison_item')::uuid;
END;
$$;

DO $$
DECLARE
    v_poison BIGINT := current_setting('test.poison_listing')::bigint;
    v_good   BIGINT := current_setting('test.good_listing')::bigint;
    v_status TEXT;
    v_state  inventory.item_state;
BEGIN
    PERFORM wallet.service_expire_listings(100);

    SELECT status::text INTO v_status FROM wallet.listing WHERE id = v_good;
    IF v_status <> 'expired' THEN
        RAISE EXCEPTION 'fail: good listing status=% expected expired', v_status;
    END IF;
    SELECT state INTO v_state FROM inventory.item
     WHERE id = current_setting('test.good_item')::uuid;
    IF v_state <> 'held' THEN
        RAISE EXCEPTION 'fail: good item state=% expected held', v_state;
    END IF;

    SELECT status::text INTO v_status FROM wallet.listing WHERE id = v_poison;
    IF v_status <> 'active' THEN
        RAISE EXCEPTION 'fail: poisoned listing status=% expected active', v_status;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM wallet.audit_log
         WHERE action = 'marketplace.expire_skip'
           AND target_id = v_poison::text
           AND metadata ->> 'sqlstate' = 'INV21'
    ) THEN
        RAISE EXCEPTION 'fail: no expire_skip audit row for listing %', v_poison;
    END IF;
END;
$$;

-- Repaired, the skipped listing expires on the next sweep and leaves no
-- poisoned row for the down body.
DO $$
DECLARE
    v_status TEXT;
BEGIN
    UPDATE inventory.item SET state = 'listing_escrow'
     WHERE id = current_setting('test.poison_item')::uuid;

    PERFORM wallet.service_expire_listings(100);

    SELECT status::text INTO v_status FROM wallet.listing
     WHERE id = current_setting('test.poison_listing')::bigint;
    IF v_status <> 'expired' THEN
        RAISE EXCEPTION 'fail: repaired listing status=% expected expired', v_status;
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (
        SELECT 1
          FROM pg_proc p
          JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'wallet'
           AND p.proname = 'service_expire_listings'
           AND p.prosrc LIKE '%expire_skip%'
    ) THEN
        RAISE EXCEPTION 'fail: service_expire_listings still isolates settles after down';
    END IF;
END;
$$;

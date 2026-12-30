-- migrate:up

-- From the Supabase advisor (docs/plans/sql-migration-audit).

-- pg_graphql: 72 of the advisor's warnings say every table anon or a signed-in
-- user can read is listed in the GraphQL schema. Nothing in this tree calls
-- /graphql/v1, and anon could no longer execute graphql_public.graphql since
-- 20261113020000, so the extension serves only as a map of what is readable.
-- Supabase's set_graphql_placeholder event trigger leaves a placeholder
-- graphql_public.graphql that answers "pg_graphql is not enabled".
DROP EXTENSION IF EXISTS pg_graphql;

-- Helpers with no search_path. Each body uses only built-ins (pg_catalog is
-- always searched) or fully qualified objects, so '' changes no result.
DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'public.update_updated_at_column()',
        'public.gen_ulid()',
        'public.user_search(text)',
        'wallet.marketplace_fee(bigint)',
        'mail.ingest_recipient_cap()',
        'mail.outbound_daily_cap()',
        'referral.reward_policy_touch()',
        'mc.trg_lot_updated_at()',
        'inventory.max_stack_qty()'
    ] LOOP
        IF to_regprocedure(f) IS NOT NULL THEN
            EXECUTE format('ALTER FUNCTION %s SET search_path = %L', f, '');
        END IF;
    END LOOP;
END
$$;

-- migrate:down

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'public.update_updated_at_column()',
        'public.gen_ulid()',
        'public.user_search(text)',
        'wallet.marketplace_fee(bigint)',
        'mail.ingest_recipient_cap()',
        'mail.outbound_daily_cap()',
        'referral.reward_policy_touch()',
        'mc.trg_lot_updated_at()',
        'inventory.max_stack_qty()'
    ] LOOP
        IF to_regprocedure(f) IS NOT NULL THEN
            EXECUTE format('ALTER FUNCTION %s RESET search_path', f);
        END IF;
    END LOOP;
END
$$;

-- Supabase's grant_pg_graphql_access event trigger restores the grants.
CREATE EXTENSION IF NOT EXISTS pg_graphql WITH SCHEMA graphql;

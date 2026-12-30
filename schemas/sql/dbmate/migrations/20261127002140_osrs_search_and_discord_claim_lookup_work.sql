-- migrate:up

-- osrs.service_search_items runs with search_path '' but called pg_trgm's
-- similarity() and % unqualified, so every call failed with "function
-- similarity(text, text) does not exist". pg_trgm's schema is looked up
-- rather than assumed (dbmate on production).
DO $mig$
DECLARE
    trgm text := (SELECT extnamespace::regnamespace::text FROM pg_extension WHERE extname = 'pg_trgm');
BEGIN
    EXECUTE format($fn$
CREATE OR REPLACE FUNCTION osrs.service_search_items(p_query text, p_limit integer DEFAULT 20)
 RETURNS TABLE(item_id bigint, name text, slug text, members boolean, icon text, similarity real)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE v_limit INTEGER;
BEGIN
    IF p_query IS NULL OR p_query = '' THEN RAISE EXCEPTION 'search query cannot be empty' USING ERRCODE = '22023'; END IF;
    v_limit := LEAST(GREATEST(COALESCE(p_limit, 20), 1), 100);
    RETURN QUERY SELECT i.item_id, i.name, i.slug, i.members, i.icon, %1$I.similarity(i.name, p_query) AS sim FROM osrs.items i WHERE i.name OPERATOR(%1$I.%%) p_query ORDER BY sim DESC, i.name LIMIT v_limit;
END; $function$
$fn$, trgm);
    -- The function runs as its owner, service_role, which must reach pg_trgm's
    -- schema; USAGE alone grants nothing on dbmate.schema_migrations.
    EXECUTE format('GRANT USAGE ON SCHEMA %I TO service_role', trgm);
END
$mig$;

-- 20260615130000 moved this function's owner from service_role to postgres,
-- which took service_role's EXECUTE with it; the discordsh bot calls it with
-- the service key, so every mention lookup was refused.
GRANT EXECUTE ON FUNCTION tracker.find_claim_identity_by_discord_id(text) TO service_role;

-- migrate:down

REVOKE EXECUTE ON FUNCTION tracker.find_claim_identity_by_discord_id(text) FROM service_role;

DO $mig$
BEGIN
    EXECUTE format('REVOKE USAGE ON SCHEMA %I FROM service_role',
                   (SELECT extnamespace::regnamespace::text FROM pg_extension WHERE extname = 'pg_trgm'));
END
$mig$;

CREATE OR REPLACE FUNCTION osrs.service_search_items(p_query text, p_limit integer DEFAULT 20)
 RETURNS TABLE(item_id bigint, name text, slug text, members boolean, icon text, similarity real)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE v_limit INTEGER;
BEGIN
    IF p_query IS NULL OR p_query = '' THEN RAISE EXCEPTION 'search query cannot be empty' USING ERRCODE = '22023'; END IF;
    v_limit := LEAST(GREATEST(COALESCE(p_limit, 20), 1), 100);
    RETURN QUERY SELECT i.item_id, i.name, i.slug, i.members, i.icon, similarity(i.name, p_query) AS sim FROM osrs.items i WHERE i.name % p_query ORDER BY sim DESC, i.name LIMIT v_limit;
END; $function$;

-- public.gen_ulid(): the 32-char hex ULID that forum, jobboard, mc, meme,
-- discordsh and staff use as a primary-key default. Mirror of migrations
-- 20260227215000, 20260330210000, 20261119140000. Review surface only.

CREATE OR REPLACE FUNCTION public.gen_ulid()
RETURNS TEXT
LANGUAGE plpgsql
SET search_path = ''
AS $$
DECLARE
    time_part TEXT := to_hex((extract(epoch FROM clock_timestamp()) * 1000)::bigint);
    rand_part TEXT := encode(extensions.gen_random_bytes(10), 'hex');
BEGIN
    RETURN lpad(time_part, 12, '0') || rand_part;
END;
$$;

COMMENT ON FUNCTION public.gen_ulid IS 'Generates a ULID-like 32-char hex string: 12-char timestamp + 20-char random';

GRANT EXECUTE ON FUNCTION public.gen_ulid() TO forgejo;

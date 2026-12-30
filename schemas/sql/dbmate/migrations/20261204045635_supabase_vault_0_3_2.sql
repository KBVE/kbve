-- migrate:up

-- 0.3.1 -> 0.3.2 only pins search_path on vault.create_secret/update_secret.
DO $mig$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'supabase_vault' AND extversion = '0.3.1')
       AND EXISTS (SELECT 1 FROM pg_available_extension_versions
                    WHERE name = 'supabase_vault' AND version = '0.3.2') THEN
        ALTER EXTENSION supabase_vault UPDATE TO '0.3.2';
    ELSE
        RAISE NOTICE 'supabase_vault update skipped: not at 0.3.1 or 0.3.2 unavailable';
    END IF;
END
$mig$;

-- migrate:down

-- Extensions ship no downgrade script.
SELECT 1;

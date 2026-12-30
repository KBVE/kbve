-- migrate:up

-- The legacy vault token RPCs have no caller; get_api_token hands back a decrypted
-- third-party secret to whoever holds the owner's session, so clients lose EXECUTE.
DO $mig$
DECLARE
    fn text;
BEGIN
    FOREACH fn IN ARRAY ARRAY[
        'public.set_api_token(text, text, text, text)',
        'public.get_api_token(uuid)',
        'public.list_api_tokens()',
        'public.delete_api_token(uuid)',
        'public.toggle_api_token_status(uuid, boolean)'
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
        'public.set_api_token(text, text, text, text)',
        'public.get_api_token(uuid)',
        'public.list_api_tokens()',
        'public.delete_api_token(uuid)',
        'public.toggle_api_token_status(uuid, boolean)'
    ] LOOP
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO authenticated', fn::regprocedure);
    END LOOP;
END
$mig$;

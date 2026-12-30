-- migrate:up

-- A name collision updated vault.secrets.secret with the plaintext; vault
-- 0.3.1 has no trigger to encrypt it, so the value was stored in the clear and
-- decrypted_secrets broke for that row. vault.update_secret encrypts. The
-- service-role checks also passed when there were no JWT claims (NULL != x).

CREATE OR REPLACE FUNCTION private.set_api_token_internal(p_user_id uuid, p_token_name text, p_service text, p_token_value text, p_description text DEFAULT NULL::text)
 RETURNS uuid
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_vault_key text;
    v_secret_id uuid;
    v_token_id uuid;
    v_clean_token_name text;
    v_clean_service text;
begin
    -- Validate user exists
    if not exists (select 1 from auth.users where id = p_user_id) then
        raise exception 'Invalid user_id';
    end if;
    
    -- Validate and clean token_name (allow more flexibility than secrets)
    if p_token_name !~ '^[a-zA-Z0-9_-]{3,64}$' then
        raise exception 'Invalid token_name format. Only a-z, A-Z, 0-9, underscore, and dash (3-64 chars) allowed.';
    end if;
    v_clean_token_name := lower(trim(p_token_name));
    
    -- Validate and clean service name
    if p_service !~ '^[a-z0-9_]{2,32}$' then
        raise exception 'Invalid service format. Only lowercase a-z, 0-9, underscore (2-32 chars) allowed.';
    end if;
    v_clean_service := lower(trim(p_service));
    
    -- Build vault key path
    v_vault_key := format('user/%s/tokens/%s/%s', p_user_id, v_clean_service, v_clean_token_name);
    
    -- Create or update the secret in vault
    begin
        select vault.create_secret(
            p_token_value, 
            v_vault_key, 
            format('API Token: %s/%s for user %s', v_clean_service, v_clean_token_name, p_user_id)
        ) into v_secret_id;
    exception 
        when unique_violation then
            select id into v_secret_id from vault.secrets where name = v_vault_key;
            perform vault.update_secret(v_secret_id, p_token_value);
    end;
    
    -- Insert or update the token reference
    insert into private.api_tokens (
        user_id, 
        token_name, 
        service, 
        vault_key, 
        description,
        is_active
    ) values (
        p_user_id, 
        v_clean_token_name, 
        v_clean_service, 
        v_vault_key, 
        p_description,
        true
    )
    on conflict (user_id, service, token_name) 
    do update set
        vault_key = excluded.vault_key,
        description = excluded.description,
        is_active = true,
        updated_at = now()
    returning id into v_token_id;
    
    return v_token_id;
end;
$function$;

CREATE OR REPLACE FUNCTION public.set_vault_secret(secret_name text, secret_value text, secret_description text DEFAULT NULL::text)
 RETURNS uuid
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_secret_id uuid;
    v_clean_name text;
begin
    -- Security check: Only allow service_role to call this function
    if (auth.jwt() ->> 'role') IS DISTINCT FROM 'service_role' then
        raise exception 'Access denied: Service role required';
    end if;
    
    -- Clean and validate the secret name
    v_clean_name := trim(secret_name);
    
    -- Additional security: Only allow setting system/service/config secrets
    if v_clean_name !~ '^(system|service|config)/' then
        raise exception 'Access denied: Only system/, service/, or config/ secrets allowed';
    end if;
    
    -- Validate name format (no user paths allowed)
    if v_clean_name ~ '^user/' then
        raise exception 'Access denied: Cannot create user secrets via this function';
    end if;
    
    -- Input validation
    if length(v_clean_name) < 3 or length(v_clean_name) > 200 then
        raise exception 'Secret name must be between 3 and 200 characters';
    end if;
    
    if length(secret_value) < 1 or length(secret_value) > 8000 then
        raise exception 'Secret value must be between 1 and 8000 characters';
    end if;
    
    -- Create or update the secret in vault
    begin
        select vault.create_secret(
            secret_value,
            v_clean_name,
            coalesce(secret_description, 'System secret created via Edge Function')
        ) into v_secret_id;
    exception 
        when unique_violation then
            select id into v_secret_id from vault.secrets where name = v_clean_name;
            perform vault.update_secret(v_secret_id, secret_value, null, secret_description);
    end;
    
    return v_secret_id;
end;
$function$;

CREATE OR REPLACE FUNCTION public.get_vault_secret_by_id(secret_id uuid)
 RETURNS TABLE(id uuid, name text, description text, decrypted_secret text, created_at timestamp with time zone, updated_at timestamp with time zone)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
begin
    -- Security check: Only allow service_role to call this function
    if (auth.jwt() ->> 'role') IS DISTINCT FROM 'service_role' then
        raise exception 'Access denied: Service role required';
    end if;
    
    -- Additional security: Only allow access to secrets with specific naming patterns
    -- This prevents access to user-specific secrets and limits to system secrets
    return query
    select 
        vault.decrypted_secrets.id,
        vault.decrypted_secrets.name,
        vault.decrypted_secrets.description,
        vault.decrypted_secrets.decrypted_secret,
        vault.decrypted_secrets.created_at,
        vault.decrypted_secrets.updated_at
    from vault.decrypted_secrets
    where vault.decrypted_secrets.id = get_vault_secret_by_id.secret_id
      -- Only allow access to system/service secrets (not user tokens)
      and vault.decrypted_secrets.name !~ '^user/.*'
      -- Optional: Add whitelist of allowed secret patterns
      and (
        vault.decrypted_secrets.name ~ '^system/.*' or 
        vault.decrypted_secrets.name ~ '^service/.*' or
        vault.decrypted_secrets.name ~ '^config/.*'
      );
end;
$function$;

CREATE OR REPLACE FUNCTION public.set_api_token(p_token_name text, p_service text, p_token_value text, p_description text DEFAULT NULL::text)
 RETURNS uuid
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_user_id uuid := auth.uid();
    v_token_id uuid;
begin

    -- [TEMP] Disable this function if they are not service role.
    if (auth.jwt() ->> 'role') IS DISTINCT FROM 'service_role' then
        raise exception 'API token creation is temporarily disabled. Please try again later.';
    end if;

    -- Authentication check
    if v_user_id is null then
        raise exception 'Not authenticated';
    end if;
    
    -- Input validation (duplicated for security)
    if p_token_name !~ '^[a-zA-Z0-9_-]{3,64}$' then
        raise exception 'Invalid token name format. Only a-z, A-Z, 0-9, underscore, and dash (3-64 chars) allowed.';
    end if;
    
    if p_service !~ '^[a-z0-9_]{2,32}$' then
        raise exception 'Invalid service format. Only lowercase a-z, 0-9, underscore (2-32 chars) allowed.';
    end if;
    
    if length(p_token_value) < 10 or length(p_token_value) > 1000 then
        raise exception 'Token value must be between 10 and 1000 characters';
    end if;
    
    if p_description is not null and length(p_description) > 500 then
        raise exception 'Description must be 500 characters or less';
    end if;
    
    -- Call internal function
    v_token_id := private.set_api_token_internal(
        v_user_id, 
        p_token_name, 
        p_service, 
        p_token_value, 
        p_description
    );
    
    return v_token_id;
end;
$function$;

-- migrate:down

CREATE OR REPLACE FUNCTION private.set_api_token_internal(p_user_id uuid, p_token_name text, p_service text, p_token_value text, p_description text DEFAULT NULL::text)
 RETURNS uuid
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_vault_key text;
    v_secret_id uuid;
    v_token_id uuid;
    v_clean_token_name text;
    v_clean_service text;
begin
    -- Validate user exists
    if not exists (select 1 from auth.users where id = p_user_id) then
        raise exception 'Invalid user_id';
    end if;
    
    -- Validate and clean token_name (allow more flexibility than secrets)
    if p_token_name !~ '^[a-zA-Z0-9_-]{3,64}$' then
        raise exception 'Invalid token_name format. Only a-z, A-Z, 0-9, underscore, and dash (3-64 chars) allowed.';
    end if;
    v_clean_token_name := lower(trim(p_token_name));
    
    -- Validate and clean service name
    if p_service !~ '^[a-z0-9_]{2,32}$' then
        raise exception 'Invalid service format. Only lowercase a-z, 0-9, underscore (2-32 chars) allowed.';
    end if;
    v_clean_service := lower(trim(p_service));
    
    -- Build vault key path
    v_vault_key := format('user/%s/tokens/%s/%s', p_user_id, v_clean_service, v_clean_token_name);
    
    -- Create or update the secret in vault
    begin
        select vault.create_secret(
            p_token_value, 
            v_vault_key, 
            format('API Token: %s/%s for user %s', v_clean_service, v_clean_token_name, p_user_id)
        ) into v_secret_id;
    exception 
        when unique_violation then
            -- If vault key exists, update the secret
            update vault.secrets 
            set secret = p_token_value, updated_at = now() 
            where name = v_vault_key;
    end;
    
    -- Insert or update the token reference
    insert into private.api_tokens (
        user_id, 
        token_name, 
        service, 
        vault_key, 
        description,
        is_active
    ) values (
        p_user_id, 
        v_clean_token_name, 
        v_clean_service, 
        v_vault_key, 
        p_description,
        true
    )
    on conflict (user_id, service, token_name) 
    do update set
        vault_key = excluded.vault_key,
        description = excluded.description,
        is_active = true,
        updated_at = now()
    returning id into v_token_id;
    
    return v_token_id;
end;
$function$;

CREATE OR REPLACE FUNCTION public.set_vault_secret(secret_name text, secret_value text, secret_description text DEFAULT NULL::text)
 RETURNS uuid
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_secret_id uuid;
    v_clean_name text;
begin
    -- Security check: Only allow service_role to call this function
    if auth.jwt() ->> 'role' != 'service_role' then
        raise exception 'Access denied: Service role required';
    end if;
    
    -- Clean and validate the secret name
    v_clean_name := trim(secret_name);
    
    -- Additional security: Only allow setting system/service/config secrets
    if v_clean_name !~ '^(system|service|config)/' then
        raise exception 'Access denied: Only system/, service/, or config/ secrets allowed';
    end if;
    
    -- Validate name format (no user paths allowed)
    if v_clean_name ~ '^user/' then
        raise exception 'Access denied: Cannot create user secrets via this function';
    end if;
    
    -- Input validation
    if length(v_clean_name) < 3 or length(v_clean_name) > 200 then
        raise exception 'Secret name must be between 3 and 200 characters';
    end if;
    
    if length(secret_value) < 1 or length(secret_value) > 8000 then
        raise exception 'Secret value must be between 1 and 8000 characters';
    end if;
    
    -- Create or update the secret in vault
    begin
        select vault.create_secret(
            secret_value,
            v_clean_name,
            coalesce(secret_description, 'System secret created via Edge Function')
        ) into v_secret_id;
    exception 
        when unique_violation then
            -- If vault key exists, update the secret
            update vault.secrets 
            set secret = secret_value, 
                updated_at = now(),
                description = coalesce(secret_description, description)
            where name = v_clean_name
            returning id into v_secret_id;
    end;
    
    return v_secret_id;
end;
$function$;

CREATE OR REPLACE FUNCTION public.get_vault_secret_by_id(secret_id uuid)
 RETURNS TABLE(id uuid, name text, description text, decrypted_secret text, created_at timestamp with time zone, updated_at timestamp with time zone)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
begin
    -- Security check: Only allow service_role to call this function
    if auth.jwt() ->> 'role' != 'service_role' then
        raise exception 'Access denied: Service role required';
    end if;
    
    -- Additional security: Only allow access to secrets with specific naming patterns
    -- This prevents access to user-specific secrets and limits to system secrets
    return query
    select 
        vault.decrypted_secrets.id,
        vault.decrypted_secrets.name,
        vault.decrypted_secrets.description,
        vault.decrypted_secrets.decrypted_secret,
        vault.decrypted_secrets.created_at,
        vault.decrypted_secrets.updated_at
    from vault.decrypted_secrets
    where vault.decrypted_secrets.id = get_vault_secret_by_id.secret_id
      -- Only allow access to system/service secrets (not user tokens)
      and vault.decrypted_secrets.name !~ '^user/.*'
      -- Optional: Add whitelist of allowed secret patterns
      and (
        vault.decrypted_secrets.name ~ '^system/.*' or 
        vault.decrypted_secrets.name ~ '^service/.*' or
        vault.decrypted_secrets.name ~ '^config/.*'
      );
end;
$function$;

CREATE OR REPLACE FUNCTION public.set_api_token(p_token_name text, p_service text, p_token_value text, p_description text DEFAULT NULL::text)
 RETURNS uuid
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_user_id uuid := auth.uid();
    v_token_id uuid;
begin

    -- [TEMP] Disable this function if they are not service role.
    if auth.jwt() ->> 'role' != 'service_role' then
        raise exception 'API token creation is temporarily disabled. Please try again later.';
    end if;

    -- Authentication check
    if v_user_id is null then
        raise exception 'Not authenticated';
    end if;
    
    -- Input validation (duplicated for security)
    if p_token_name !~ '^[a-zA-Z0-9_-]{3,64}$' then
        raise exception 'Invalid token name format. Only a-z, A-Z, 0-9, underscore, and dash (3-64 chars) allowed.';
    end if;
    
    if p_service !~ '^[a-z0-9_]{2,32}$' then
        raise exception 'Invalid service format. Only lowercase a-z, 0-9, underscore (2-32 chars) allowed.';
    end if;
    
    if length(p_token_value) < 10 or length(p_token_value) > 1000 then
        raise exception 'Token value must be between 10 and 1000 characters';
    end if;
    
    if p_description is not null and length(p_description) > 500 then
        raise exception 'Description must be 500 characters or less';
    end if;
    
    -- Call internal function
    v_token_id := private.set_api_token_internal(
        v_user_id, 
        p_token_name, 
        p_service, 
        p_token_value, 
        p_description
    );
    
    return v_token_id;
end;
$function$;

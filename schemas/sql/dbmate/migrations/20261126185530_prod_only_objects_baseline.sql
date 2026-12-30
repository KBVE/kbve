-- migrate:up

-- Objects production has that no migration created; they were applied by hand
-- from schema/ before dbmate. Every block creates only what is missing, so on
-- production this changes nothing. Definitions are production's, 2026-11-26.

DO $mig$
BEGIN
    IF to_regclass('tracker.cluster_management') IS NULL THEN
        CREATE TABLE tracker.cluster_management (
            id uuid DEFAULT extensions.uuid_generate_v4() NOT NULL,
            instance_id text NOT NULL,
            cluster_name text NOT NULL,
            shard_id integer NOT NULL,
            total_shards integer DEFAULT 2 NOT NULL,
            status text DEFAULT 'active'::text NOT NULL,
            last_heartbeat timestamp with time zone DEFAULT now() NOT NULL,
            created_at timestamp with time zone DEFAULT now() NOT NULL,
            updated_at timestamp with time zone DEFAULT now() NOT NULL,
            hostname text,
            pod_ip inet,
            node_name text,
            namespace text DEFAULT 'discord'::text,
            guild_count integer DEFAULT 0,
            latency_ms numeric(10,2) DEFAULT 0,
            memory_usage_mb numeric(10,2) DEFAULT 0,
            cpu_usage_percent numeric(5,2) DEFAULT 0,
            bot_version text,
            deployment_version text,
            CONSTRAINT cluster_management_pkey PRIMARY KEY (id),
            CONSTRAINT cluster_management_cluster_name_shard_id_key UNIQUE (cluster_name, shard_id),
            CONSTRAINT cluster_management_instance_id_cluster_name_key UNIQUE (instance_id, cluster_name),
            CONSTRAINT cluster_management_guild_count_check CHECK ((guild_count >= 0)),
            CONSTRAINT cluster_management_latency_ms_check CHECK ((latency_ms >= (0)::numeric)),
            CONSTRAINT cluster_management_shard_id_check CHECK ((shard_id >= 0)),
            CONSTRAINT cluster_management_status_check CHECK ((status = ANY (ARRAY['active'::text, 'inactive'::text, 'error'::text, 'starting'::text, 'stopping'::text]))),
            CONSTRAINT cluster_management_total_shards_check CHECK ((total_shards > 0))
        );
        CREATE INDEX idx_cluster_management_active_status ON tracker.cluster_management USING btree (status, cluster_name) WHERE (status = 'active'::text);
        CREATE INDEX idx_cluster_management_heartbeat ON tracker.cluster_management USING btree (last_heartbeat DESC);
        CREATE INDEX idx_cluster_management_instance_lookup ON tracker.cluster_management USING btree (instance_id, cluster_name);
        CREATE INDEX idx_cluster_management_shard_assignment ON tracker.cluster_management USING btree (cluster_name, shard_id);
        CREATE INDEX idx_cluster_management_stale_cleanup ON tracker.cluster_management USING btree (last_heartbeat) WHERE (status <> 'inactive'::text);
        COMMENT ON TABLE tracker.cluster_management IS 'Discord bot shard coordination across clusters';
        ALTER TABLE tracker.cluster_management ENABLE ROW LEVEL SECURITY;
        CREATE POLICY deny_anon_access ON tracker.cluster_management TO anon USING (false);
        CREATE POLICY deny_authenticated_access ON tracker.cluster_management TO authenticated USING (false);
        CREATE POLICY service_role_full_access ON tracker.cluster_management TO service_role USING (true) WITH CHECK (true);
        GRANT ALL ON TABLE tracker.cluster_management TO service_role;
        ALTER TABLE tracker.cluster_management OWNER TO supabase_admin;
    END IF;

    IF to_regclass('private.api_tokens') IS NULL THEN
        CREATE TABLE private.api_tokens (
            id uuid DEFAULT gen_random_uuid() NOT NULL,
            user_id uuid NOT NULL,
            token_name text NOT NULL,
            service text NOT NULL,
            vault_key text NOT NULL,
            description text,
            is_active boolean DEFAULT true,
            created_at timestamp with time zone DEFAULT now(),
            updated_at timestamp with time zone DEFAULT now(),
            CONSTRAINT api_tokens_pkey PRIMARY KEY (id),
            CONSTRAINT unique_user_service_token_name UNIQUE (user_id, service, token_name),
            CONSTRAINT api_tokens_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE
        );
        CREATE INDEX idx_api_tokens_active ON private.api_tokens USING btree (is_active) WHERE (is_active = true);
        CREATE INDEX idx_api_tokens_service ON private.api_tokens USING btree (service);
        CREATE INDEX idx_api_tokens_user_id ON private.api_tokens USING btree (user_id);
        ALTER TABLE private.api_tokens ENABLE ROW LEVEL SECURITY;
        CREATE POLICY "No access by default" ON private.api_tokens USING (false);
        GRANT ALL ON TABLE private.api_tokens TO service_role;
        ALTER TABLE private.api_tokens OWNER TO supabase_admin;
    END IF;

    IF to_regclass('profile.username_banlist') IS NULL THEN
        CREATE TABLE profile.username_banlist (
            id bigserial NOT NULL,
            pattern text NOT NULL,
            description text,
            is_active boolean DEFAULT true NOT NULL,
            category text DEFAULT 'reserved'::text NOT NULL,
            CONSTRAINT username_banlist_pkey PRIMARY KEY (id),
            CONSTRAINT username_banlist_pattern_key UNIQUE (pattern)
        );
        COMMENT ON TABLE profile.username_banlist IS 'List of banned username patterns (regex or fragments), enforced in normalize_username().';
        COMMENT ON COLUMN profile.username_banlist.pattern IS 'Regex or literal fragment checked against canonical username.';
        COMMENT ON COLUMN profile.username_banlist.is_active IS 'Soft flag so ban rules can be disabled without deleting rows.';
        COMMENT ON COLUMN profile.username_banlist.category IS 'Why the pattern is banned: profanity/slur apply to chat too; reserved is username-only.';
        ALTER TABLE profile.username_banlist ENABLE ROW LEVEL SECURITY;
        CREATE POLICY service_role_full_access ON profile.username_banlist TO service_role USING (true) WITH CHECK (true);
        GRANT ALL ON TABLE profile.username_banlist TO service_role;
        ALTER TABLE profile.username_banlist OWNER TO supabase_admin;
    END IF;

    IF to_regclass('profile.username_reservation') IS NULL THEN
        CREATE TABLE profile.username_reservation (
            id bigserial NOT NULL,
            user_id uuid NOT NULL,
            reserved_username text NOT NULL COLLATE pg_catalog."C",
            is_active boolean DEFAULT true NOT NULL,
            CONSTRAINT username_reservation_pkey PRIMARY KEY (id),
            CONSTRAINT username_reservation_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE,
            CONSTRAINT username_res_format_chk CHECK ((reserved_username ~ '^[a-z0-9_-]+$'::text)),
            CONSTRAINT username_res_length_chk CHECK (((char_length(reserved_username) >= 3) AND (char_length(reserved_username) <= 63))),
            CONSTRAINT username_res_lower_chk CHECK ((reserved_username = lower((reserved_username COLLATE "C")))),
            CONSTRAINT username_res_trim_chk CHECK ((reserved_username = btrim(reserved_username)))
        );
        CREATE UNIQUE INDEX idx_profile_username_reservation_active_unique ON profile.username_reservation USING btree (reserved_username) WHERE is_active;
        CREATE INDEX idx_profile_username_reservation_user_id ON profile.username_reservation USING btree (user_id);
        CREATE UNIQUE INDEX idx_profile_username_reservation_user_name_active ON profile.username_reservation USING btree (user_id, reserved_username) WHERE is_active;
        COMMENT ON TABLE profile.username_reservation IS 'Username reservations controlled exclusively by backend service-role.';
        COMMENT ON COLUMN profile.username_reservation.user_id IS 'Supabase auth.users.id owning this reservation.';
        COMMENT ON COLUMN profile.username_reservation.reserved_username IS 'Username reserved by the owner.';
        COMMENT ON COLUMN profile.username_reservation.is_active IS 'Active reservation flag; allows historical records without delete.';
        ALTER TABLE profile.username_reservation ENABLE ROW LEVEL SECURITY;
        CREATE POLICY service_role_full_access ON profile.username_reservation TO service_role USING (true) WITH CHECK (true);
        GRANT ALL ON TABLE profile.username_reservation TO service_role;
        GRANT ALL ON SEQUENCE profile.username_reservation_id_seq TO service_role;
        ALTER TABLE profile.username_reservation OWNER TO supabase_admin;
    END IF;
END
$mig$;

-- profile.username exists from the migrations without production's checks,
-- RLS and service_role access. Each piece is added only where absent.
DO $mig$
DECLARE
    c RECORD;
BEGIN
    FOR c IN SELECT * FROM (VALUES
        ('username_format_chk', $$CHECK ((username ~ '^[a-z0-9_-]+$'::text))$$),
        ('username_length_chk', $$CHECK (((char_length(username) >= 3) AND (char_length(username) <= 63)))$$),
        ('username_lowercase_chk', $$CHECK ((username = lower((username COLLATE "C"))))$$),
        ('username_trim_chk', $$CHECK ((username = btrim(username)))$$)
    ) AS v(name, def) LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid = 'profile.username'::regclass AND conname = c.name) THEN
            EXECUTE format('ALTER TABLE profile.username ADD CONSTRAINT %I %s', c.name, c.def);
        END IF;
    END LOOP;

    IF to_regclass('profile.idx_profile_username_unique') IS NULL THEN
        CREATE UNIQUE INDEX idx_profile_username_unique ON profile.username USING btree (username);
    END IF;
    IF EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid = 'profile.username'::regclass AND conname = 'username_username_key') THEN
        ALTER TABLE profile.username DROP CONSTRAINT username_username_key;
    END IF;

    IF NOT (SELECT relrowsecurity FROM pg_class WHERE oid = 'profile.username'::regclass) THEN
        ALTER TABLE profile.username ENABLE ROW LEVEL SECURITY;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_policy WHERE polrelid = 'profile.username'::regclass AND polname = 'service_role_full_access') THEN
        CREATE POLICY service_role_full_access ON profile.username TO service_role USING (true) WITH CHECK (true);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_policy WHERE polrelid = 'profile.username'::regclass AND polname = 'postgres_select') THEN
        CREATE POLICY postgres_select ON profile.username FOR SELECT TO postgres USING (true);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_policy WHERE polrelid = 'profile.username'::regclass AND polname = 'supabase_auth_admin_select') THEN
        CREATE POLICY supabase_auth_admin_select ON profile.username FOR SELECT TO supabase_auth_admin USING (true);
    END IF;
    IF NOT has_table_privilege('service_role', 'profile.username', 'INSERT') THEN
        GRANT ALL ON TABLE profile.username TO service_role;
    END IF;
    IF (SELECT attcollation FROM pg_attribute WHERE attrelid = 'profile.username'::regclass AND attname = 'username')
       <> 'pg_catalog."C"'::regcollation THEN
        ALTER TABLE profile.username ALTER COLUMN username TYPE text COLLATE pg_catalog."C";
    END IF;
    IF obj_description('profile.username'::regclass, 'pg_class') IS NULL THEN
        COMMENT ON TABLE profile.username IS 'Canonical usernames controlled exclusively by backend service-role.';
        COMMENT ON COLUMN profile.username.user_id IS 'Primary key and 1:1 mapping to Supabase auth.users.id.';
        COMMENT ON COLUMN profile.username.username IS 'Lowercase ASCII username, punycode/xn-- future-safe.';
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('private.delete_api_token_internal(uuid,uuid)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION private.delete_api_token_internal(p_user_id uuid, p_token_id uuid)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_vault_key text;
begin
    -- Get vault key and validate ownership
    select vault_key into v_vault_key
    from private.api_tokens
    where id = p_token_id and user_id = p_user_id;
    
    if not found then
        raise exception 'Token not found or not owned by user';
    end if;
    
    -- Delete from vault first
    delete from vault.secrets where name = v_vault_key;
    
    -- Delete the reference
    delete from private.api_tokens 
    where id = p_token_id and user_id = p_user_id;
end;
$function$
$fn$;
        ALTER FUNCTION private.delete_api_token_internal(uuid,uuid) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION private.delete_api_token_internal(uuid,uuid) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION private.delete_api_token_internal(uuid,uuid) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('private.get_api_token_internal(uuid,uuid)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION private.get_api_token_internal(p_user_id uuid, p_token_id uuid)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_vault_key text;
    v_token_value text;
begin
    -- Validate user and get vault key
    select vault_key into v_vault_key
    from private.api_tokens
    where id = p_token_id 
      and user_id = p_user_id 
      and is_active = true;
    
    if not found then
        raise exception 'Token not found or not accessible';
    end if;
    
    -- Get decrypted token from vault
    select decrypted_secret into v_token_value
    from vault.decrypted_secrets
    where name = v_vault_key;
    
    if v_token_value is null then
        raise exception 'Token value not found in vault';
    end if;
    
    return v_token_value;
end;
$function$
$fn$;
        ALTER FUNCTION private.get_api_token_internal(uuid,uuid) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION private.get_api_token_internal(uuid,uuid) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION private.get_api_token_internal(uuid,uuid) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('private.set_api_token_internal(uuid,text,text,text,text)') IS NULL THEN
        EXECUTE $fn$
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
$function$
$fn$;
        ALTER FUNCTION private.set_api_token_internal(uuid,text,text,text,text) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION private.set_api_token_internal(uuid,text,text,text,text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION private.set_api_token_internal(uuid,text,text,text,text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.normalize_username(text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.normalize_username(p_username text)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_trimmed    text;
    v_normalized text;
BEGIN
    IF p_username IS NULL THEN
        RAISE EXCEPTION 'Username cannot be NULL'
            USING ERRCODE = '22004';
    END IF;

    v_trimmed := btrim(p_username);

    IF v_trimmed = '' THEN
        RAISE EXCEPTION 'Username cannot be empty or whitespace'
            USING ERRCODE = '22023';
    END IF;

    v_normalized := lower(v_trimmed COLLATE "C");

    -- Length guard
    IF char_length(v_normalized) < 3 OR char_length(v_normalized) > 63 THEN
        RAISE EXCEPTION 'Username length must be between 3 and 63 characters'
            USING ERRCODE = '22023';
    END IF;

    -- Character class guard
    IF v_normalized !~ '^[a-z0-9_-]+$' THEN
        RAISE EXCEPTION 'Username may only contain lowercase letters, digits, underscores, and hyphens'
            USING ERRCODE = '22023';
    END IF;

    -- Reserved prefix guard
    IF v_normalized LIKE 'xn--%' THEN
        RAISE EXCEPTION 'Usernames starting with "xn--" are reserved'
            USING ERRCODE = '22023';
    END IF;

    -- Banlist guard (regex/fragment based)
    PERFORM profile.ensure_username_not_banned(v_normalized);

    RETURN v_normalized;
END;
$function$
$fn$;
        ALTER FUNCTION profile.normalize_username(text) OWNER TO service_role;
        REVOKE ALL ON FUNCTION profile.normalize_username(text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION profile.normalize_username(text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.ensure_username_not_banned(text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.ensure_username_not_banned(p_username text)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_pattern text;
BEGIN
    -- NULL here is a programming error upstream
    IF p_username IS NULL THEN
        RAISE EXCEPTION
            'ensure_username_not_banned: p_username cannot be NULL'
            USING ERRCODE = '22004';
    END IF;

    -- Find any active pattern that matches the username
    SELECT b.pattern
    INTO v_pattern
    FROM profile.username_banlist AS b
    WHERE b.is_active
      AND p_username ~ b.pattern
    LIMIT 1;

    IF v_pattern IS NOT NULL THEN
        RAISE EXCEPTION
            'Username is not allowed'
            USING
                ERRCODE = '22023',
                DETAIL  = format('Banned pattern matched: "%s"', v_pattern);
    END IF;
END;
$function$
$fn$;
        ALTER FUNCTION profile.ensure_username_not_banned(text) OWNER TO service_role;
        REVOKE ALL ON FUNCTION profile.ensure_username_not_banned(text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION profile.ensure_username_not_banned(text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.trg_username_before_ins_upd()') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.trg_username_before_ins_upd()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO ''
AS $function$
DECLARE
    res_owner UUID;
BEGIN
    -- Serialize operations per username to avoid reservation/claim races
    PERFORM pg_advisory_xact_lock(hashtext(NEW.username));

    -- Is there an active reservation for this username?
    SELECT r.user_id
    INTO res_owner
    FROM profile.username_reservation AS r
    WHERE r.reserved_username = NEW.username
      AND r.is_active
    LIMIT 1;

    IF res_owner IS NOT NULL THEN
        -- Reserved by someone else -> block
        IF res_owner <> NEW.user_id THEN
            RAISE EXCEPTION
                'Username "%" is reserved by another user.',
                NEW.username
                USING ERRCODE = 'unique_violation';
        END IF;

        -- Reserved by the same user -> allow claim and clear reservation
        UPDATE profile.username_reservation
        SET is_active = FALSE
        WHERE user_id = NEW.user_id
          AND reserved_username = NEW.username
          AND is_active;
    END IF;

    RETURN NEW;
END;
$function$
$fn$;
        ALTER FUNCTION profile.trg_username_before_ins_upd() OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION profile.trg_username_before_ins_upd() FROM PUBLIC, anon, authenticated;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.trg_username_reservation_before_ins_upd()') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.trg_username_reservation_before_ins_upd()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO ''
AS $function$
BEGIN
    -- Serialize operations per username to avoid reservation/claim races
    PERFORM pg_advisory_xact_lock(hashtext(NEW.reserved_username));

    IF NEW.is_active THEN
        IF EXISTS (
            SELECT 1
            FROM profile.username AS u
            WHERE u.username = NEW.reserved_username
        ) THEN
            RAISE EXCEPTION
                'Cannot reserve username "%": it is already taken.',
                NEW.reserved_username
                USING ERRCODE = 'unique_violation';
        END IF;
    END IF;

    RETURN NEW;
END;
$function$
$fn$;
        ALTER FUNCTION profile.trg_username_reservation_before_ins_upd() OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION profile.trg_username_reservation_before_ins_upd() FROM PUBLIC, anon, authenticated;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.get_id_by_username(text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.get_id_by_username(p_username text)
 RETURNS uuid
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_canonical text;
    v_user_id   uuid;
BEGIN
    -- Normalize + validate the username (belt & suspenders)
    v_canonical := profile.normalize_username(p_username);

    -- Look up the user_id for this canonical username
    SELECT u.user_id
    INTO v_user_id
    FROM profile.username AS u
    WHERE u.username = v_canonical;

    -- If not found, just return NULL (you can change this to RAISE if you prefer)
    RETURN v_user_id;
END;
$function$
$fn$;
        ALTER FUNCTION profile.get_id_by_username(text) OWNER TO service_role;
        REVOKE ALL ON FUNCTION profile.get_id_by_username(text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION profile.get_id_by_username(text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.get_username_by_id(uuid)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.get_username_by_id(p_user_id uuid)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_username text;
BEGIN
    -- Reject NULL input early (belt & suspenders)
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION
            'p_user_id cannot be NULL'
            USING ERRCODE = '22004';
    END IF;

    SELECT u.username
    INTO v_username
    FROM profile.username AS u
    WHERE u.user_id = p_user_id;

    -- Return NULL if no match exists (admin-friendly)
    RETURN v_username;
END;
$function$
$fn$;
        ALTER FUNCTION profile.get_username_by_id(uuid) OWNER TO service_role;
        REVOKE ALL ON FUNCTION profile.get_username_by_id(uuid) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION profile.get_username_by_id(uuid) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.service_add_username(uuid,text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.service_add_username(p_user_id uuid, p_username text)
 RETURNS profile.username
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_row       profile.username;
    v_canonical text;
BEGIN
    -- Normalize + validate input
    v_canonical := profile.normalize_username(p_username);

    -- Lock on canonical username to serialize with trigger checks
    PERFORM pg_advisory_xact_lock(hashtext(v_canonical));

    -- Ensure user doesn't already have a username
    IF EXISTS (
        SELECT 1
        FROM profile.username AS u
        WHERE u.user_id = p_user_id
    ) THEN
        RAISE EXCEPTION
            'User % already has a username',
            p_user_id
            USING ERRCODE = 'unique_violation';
    END IF;

    -- Insert canonicalized username and return the row
    INSERT INTO profile.username (user_id, username)
    VALUES (p_user_id, v_canonical)
    RETURNING * INTO v_row;

    RETURN v_row;
END;
$function$
$fn$;
        ALTER FUNCTION profile.service_add_username(uuid,text) OWNER TO service_role;
        REVOKE ALL ON FUNCTION profile.service_add_username(uuid,text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION profile.service_add_username(uuid,text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.service_reserve_username(uuid,text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.service_reserve_username(p_user_id uuid, p_username text)
 RETURNS profile.username_reservation
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_row       profile.username_reservation;
    v_canonical text;
BEGIN
    -- Normalize + validate input
    v_canonical := profile.normalize_username(p_username);

    -- Serialize on canonical username to avoid races
    PERFORM pg_advisory_xact_lock(hashtext(v_canonical));

    -- Prevent reserving a username that is already claimed
    IF EXISTS (
        SELECT 1
        FROM profile.username AS u
        WHERE u.username = v_canonical
    ) THEN
        RAISE EXCEPTION
            'Cannot reserve username "%": it is already taken.',
            v_canonical
            USING ERRCODE = 'unique_violation';
    END IF;

    -- Insert active reservation; uniqueness constraints enforce:
    --  - one active reservation per username
    --  - one active reservation per (user, username)
    INSERT INTO profile.username_reservation (user_id, reserved_username, is_active)
    VALUES (p_user_id, v_canonical, TRUE)
    RETURNING * INTO v_row;

    RETURN v_row;
END;
$function$
$fn$;
        ALTER FUNCTION profile.service_reserve_username(uuid,text) OWNER TO service_role;
        REVOKE ALL ON FUNCTION profile.service_reserve_username(uuid,text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION profile.service_reserve_username(uuid,text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.proxy_add_username(text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.proxy_add_username(p_username text)
 RETURNS profile.username
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_user_id   uuid;
    v_row       profile.username;
    v_canonical text;
BEGIN
    v_user_id := auth.uid();
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'Not authenticated'
            USING ERRCODE = '28000';
    END IF;

    IF EXISTS (
        SELECT 1
        FROM profile.username AS u
        WHERE u.user_id = v_user_id
    ) THEN
        RAISE EXCEPTION 'Username already set for this user'
            USING ERRCODE = 'unique_violation';
    END IF;

    -- Optional belt-and-suspenders normalization prior to delegation
    v_canonical := profile.normalize_username(p_username);

    v_row := profile.service_add_username(v_user_id, v_canonical);
    RETURN v_row;
END;
$function$
$fn$;
        ALTER FUNCTION profile.proxy_add_username(text) OWNER TO service_role;
        REVOKE ALL ON FUNCTION profile.proxy_add_username(text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION profile.proxy_add_username(text) TO service_role, authenticated;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('profile.proxy_reserve_username(text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION profile.proxy_reserve_username(p_username text)
 RETURNS profile.username_reservation
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_user_id   uuid;
    v_row       profile.username_reservation;
    v_canonical text;
BEGIN
    v_user_id := auth.uid();
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'Not authenticated'
            USING ERRCODE = '28000';
    END IF;

    -- Normalize early (belt + suspenders)
    v_canonical := profile.normalize_username(p_username);

    -- Optional: you can check here if this user already has an active
    -- reservation for this username; the unique index will also enforce it.
    IF EXISTS (
        SELECT 1
        FROM profile.username_reservation r
        WHERE r.user_id = v_user_id
          AND r.reserved_username = v_canonical
          AND r.is_active
    ) THEN
        RAISE EXCEPTION
            'You already have an active reservation for username "%"',
            v_canonical
            USING ERRCODE = 'unique_violation';
    END IF;

    -- Delegate to the service-level function
    v_row := profile.service_reserve_username(v_user_id, v_canonical);
    RETURN v_row;
END;
$function$
$fn$;
        ALTER FUNCTION profile.proxy_reserve_username(text) OWNER TO service_role;
        REVOKE ALL ON FUNCTION profile.proxy_reserve_username(text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION profile.proxy_reserve_username(text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.update_updated_at_column()') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION public.update_updated_at_column()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO ''
AS $function$
BEGIN
    NEW.updated_at = NOW();
    RETURN NEW;
END;
$function$
$fn$;
        ALTER FUNCTION public.update_updated_at_column() OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.update_updated_at_column() FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.update_updated_at_column() TO service_role, postgres;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.get_vault_secret_by_id(uuid)') IS NULL THEN
        EXECUTE $fn$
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
$function$
$fn$;
        ALTER FUNCTION public.get_vault_secret_by_id(uuid) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.get_vault_secret_by_id(uuid) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.get_vault_secret_by_id(uuid) TO service_role, postgres;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.set_vault_secret(text,text,text)') IS NULL THEN
        EXECUTE $fn$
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
$function$
$fn$;
        ALTER FUNCTION public.set_vault_secret(text,text,text) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.set_vault_secret(text,text,text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.set_vault_secret(text,text,text) TO service_role, postgres;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.set_api_token(text,text,text,text)') IS NULL THEN
        EXECUTE $fn$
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
$function$
$fn$;
        ALTER FUNCTION public.set_api_token(text,text,text,text) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.set_api_token(text,text,text,text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.set_api_token(text,text,text,text) TO authenticated, service_role, postgres;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.get_api_token(uuid)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION public.get_api_token(p_token_id uuid)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_user_id uuid := auth.uid();
    v_token_value text;
begin
    -- Authentication check
    if v_user_id is null then
        raise exception 'Not authenticated';
    end if;
    
    -- Call internal function
    v_token_value := private.get_api_token_internal(v_user_id, p_token_id);
    
    return v_token_value;
end;
$function$
$fn$;
        ALTER FUNCTION public.get_api_token(uuid) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.get_api_token(uuid) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.get_api_token(uuid) TO authenticated, service_role, postgres;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.list_api_tokens()') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION public.list_api_tokens()
 RETURNS TABLE(id uuid, token_name text, service text, description text, is_active boolean, created_at timestamp with time zone, updated_at timestamp with time zone)
 LANGUAGE sql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
    select 
        id,
        token_name,
        service,
        description,
        is_active,
        created_at,
        updated_at
    from private.api_tokens
    where user_id = auth.uid()
    order by service, token_name;
$function$
$fn$;
        ALTER FUNCTION public.list_api_tokens() OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.list_api_tokens() FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.list_api_tokens() TO authenticated, service_role, postgres;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.delete_api_token(uuid)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION public.delete_api_token(p_token_id uuid)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_user_id uuid := auth.uid();
begin
    -- Authentication check
    if v_user_id is null then
        raise exception 'Not authenticated';
    end if;
    
    -- Call internal function
    perform private.delete_api_token_internal(v_user_id, p_token_id);
end;
$function$
$fn$;
        ALTER FUNCTION public.delete_api_token(uuid) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.delete_api_token(uuid) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.delete_api_token(uuid) TO authenticated, service_role, postgres;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.toggle_api_token_status(uuid,boolean)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION public.toggle_api_token_status(p_token_id uuid, p_is_active boolean)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
    v_user_id uuid := auth.uid();
begin
    -- Authentication check
    if v_user_id is null then
        raise exception 'Not authenticated';
    end if;
    
    -- Update token status
    update private.api_tokens
    set is_active = p_is_active,
        updated_at = now()
    where id = p_token_id 
      and user_id = v_user_id;
    
    if not found then
        raise exception 'Token not found or not owned by user';
    end if;
end;
$function$
$fn$;
        ALTER FUNCTION public.toggle_api_token_status(uuid,boolean) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.toggle_api_token_status(uuid,boolean) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.toggle_api_token_status(uuid,boolean) TO authenticated, service_role, postgres;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.update_updated_at_column()') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.update_updated_at_column()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO ''
AS $function$
BEGIN
    NEW.updated_at = NOW();
    RETURN NEW;
END;
$function$
$fn$;
        ALTER FUNCTION tracker.update_updated_at_column() OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.update_updated_at_column() FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.update_updated_at_column() TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.check_provider_exists(text,text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.check_provider_exists(p_provider text, p_provider_id text)
 RETURNS TABLE("exists" boolean, user_id uuid, linked_at timestamp with time zone)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    RETURN QUERY
    SELECT 
        (i.id IS NOT NULL) as "exists",
        i.user_id,
        i.created_at
    FROM auth.identities i
    WHERE i.provider = LOWER(p_provider)
    AND i.provider_id = p_provider_id
    LIMIT 1;
END;
$function$
$fn$;
        ALTER FUNCTION tracker.check_provider_exists(text,text) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.check_provider_exists(text,text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.check_provider_exists(text,text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.cleanup_stale_assignments(interval)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.cleanup_stale_assignments(p_stale_threshold interval DEFAULT '00:10:00'::interval)
 RETURNS TABLE(cleaned_count integer, affected_instances text[])
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    deleted_count INTEGER;
    affected_list TEXT[];
BEGIN
    -- Get list of instances being cleaned up
    SELECT ARRAY_AGG(instance_id || '/' || cluster_name) INTO affected_list
    FROM tracker.cluster_management 
    WHERE last_heartbeat < (NOW() - p_stale_threshold)
    AND status != 'inactive';
    
    -- Delete stale assignments
    DELETE FROM tracker.cluster_management 
    WHERE last_heartbeat < (NOW() - p_stale_threshold)
    AND status != 'inactive';
    
    GET DIAGNOSTICS deleted_count = ROW_COUNT;
    
    -- Return results
    RETURN QUERY SELECT deleted_count, COALESCE(affected_list, ARRAY[]::TEXT[]);
END;
$function$
$fn$;
        ALTER FUNCTION tracker.cleanup_stale_assignments(interval) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.cleanup_stale_assignments(interval) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.cleanup_stale_assignments(interval) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.find_user_by_discord_id(text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.find_user_by_discord_id(p_discord_id text)
 RETURNS TABLE(user_id uuid, email text, discord_username text, discord_avatar text, full_name text, raw_metadata jsonb, created_at timestamp with time zone, last_sign_in timestamp with time zone, provider_created_at timestamp with time zone)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    RETURN QUERY
    SELECT 
        u.id,
        u.email::TEXT,
        (u.raw_user_meta_data->>'user_name')::TEXT,
        (u.raw_user_meta_data->>'picture')::TEXT,
        (u.raw_user_meta_data->>'full_name')::TEXT,
        u.raw_user_meta_data,
        u.created_at,
        u.last_sign_in_at,
        i.created_at
    FROM auth.identities i
    JOIN auth.users u ON u.id = i.user_id
    WHERE i.provider = 'discord' 
    AND i.provider_id = p_discord_id;
END;
$function$
$fn$;
        ALTER FUNCTION tracker.find_user_by_discord_id(text) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.find_user_by_discord_id(text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.find_user_by_discord_id(text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.find_user_by_provider(text,text)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.find_user_by_provider(p_provider text, p_provider_id text)
 RETURNS TABLE(user_id uuid, email text, username text, avatar_url text, full_name text, raw_metadata jsonb, identity_data jsonb, provider_created_at timestamp with time zone, last_sign_in timestamp with time zone)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    RETURN QUERY
    SELECT 
        u.id,
        u.email::TEXT,
        (u.raw_user_meta_data->>'user_name')::TEXT,
        COALESCE(
            u.raw_user_meta_data->>'picture', 
            u.raw_user_meta_data->>'avatar_url'
        )::TEXT,
        (u.raw_user_meta_data->>'full_name')::TEXT,
        u.raw_user_meta_data,
        i.identity_data,
        i.created_at,
        u.last_sign_in_at
    FROM auth.identities i
    JOIN auth.users u ON u.id = i.user_id
    WHERE i.provider = LOWER(p_provider)
    AND i.provider_id = p_provider_id;
END;
$function$
$fn$;
        ALTER FUNCTION tracker.find_user_by_provider(text,text) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.find_user_by_provider(text,text) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.find_user_by_provider(text,text) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.find_users_by_email_pattern(text,integer)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.find_users_by_email_pattern(p_email_pattern text, p_limit integer DEFAULT 10)
 RETURNS TABLE(user_id uuid, email text, provider_count integer, providers text[], created_at timestamp with time zone, last_sign_in timestamp with time zone)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    RETURN QUERY
    SELECT 
        u.id,
        u.email::TEXT,
        COUNT(i.provider)::INTEGER,
        ARRAY_AGG(i.provider ORDER BY i.provider),
        u.created_at,
        u.last_sign_in_at
    FROM auth.users u
    LEFT JOIN auth.identities i ON i.user_id = u.id
    WHERE u.email ILIKE '%' || p_email_pattern || '%'
    GROUP BY u.id, u.email, u.created_at, u.last_sign_in_at
    ORDER BY u.created_at DESC
    LIMIT p_limit;
END;
$function$
$fn$;
        ALTER FUNCTION tracker.find_users_by_email_pattern(text,integer) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.find_users_by_email_pattern(text,integer) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.find_users_by_email_pattern(text,integer) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.get_next_available_shard(text,integer,interval)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.get_next_available_shard(p_cluster_name text, p_total_shards integer DEFAULT 2, p_active_threshold interval DEFAULT '00:05:00'::interval)
 RETURNS TABLE(shard_id integer, assignment_strategy text, active_shards integer[])
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    next_shard INTEGER;
    used_shards INTEGER[];
    assignment_method TEXT;
BEGIN
    -- Input validation
    IF p_total_shards <= 0 THEN
        RAISE EXCEPTION 'Total shards must be greater than 0';
    END IF;
    
    -- Get currently active shards for this cluster
    SELECT ARRAY_AGG(cm.shard_id ORDER BY cm.shard_id) INTO used_shards
    FROM tracker.cluster_management cm
    WHERE cm.cluster_name = p_cluster_name 
    AND cm.last_heartbeat > (NOW() - p_active_threshold)
    AND cm.status = 'active';
    
    -- If no active shards, assign shard 0
    IF used_shards IS NULL OR array_length(used_shards, 1) IS NULL THEN
        assignment_method := 'first_assignment';
        next_shard := 0;
    ELSE
        -- Find first available shard
        next_shard := NULL;
        FOR i IN 0..(p_total_shards - 1) LOOP
            IF NOT (i = ANY(used_shards)) THEN
                next_shard := i;
                assignment_method := 'available_slot';
                EXIT;
            END IF;
        END LOOP;
        
        -- If all shards are taken, use round-robin
        IF next_shard IS NULL THEN
            next_shard := array_length(used_shards, 1) % p_total_shards;
            assignment_method := 'round_robin';
        END IF;
    END IF;
    
    -- Return the assignment information
    RETURN QUERY SELECT 
        next_shard, 
        assignment_method,
        COALESCE(used_shards, ARRAY[]::INTEGER[]);
END;
$function$
$fn$;
        ALTER FUNCTION tracker.get_next_available_shard(text,integer,interval) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.get_next_available_shard(text,integer,interval) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.get_next_available_shard(text,integer,interval) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.get_user_all_providers(uuid)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.get_user_all_providers(p_user_id uuid)
 RETURNS TABLE(provider text, provider_id text, linked_at timestamp with time zone, last_sign_in_at timestamp with time zone, identity_data jsonb, email text, username text, avatar_url text)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    RETURN QUERY
    SELECT 
        i.provider,
        i.provider_id,
        i.created_at,
        i.last_sign_in_at,
        i.identity_data,
        u.email::TEXT,
        (u.raw_user_meta_data->>'user_name')::TEXT,
        COALESCE(
            u.raw_user_meta_data->>'picture', 
            u.raw_user_meta_data->>'avatar_url'
        )::TEXT
    FROM auth.identities i
    JOIN auth.users u ON u.id = i.user_id
    WHERE i.user_id = p_user_id
    ORDER BY i.provider;
END;
$function$
$fn$;
        ALTER FUNCTION tracker.get_user_all_providers(uuid) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.get_user_all_providers(uuid) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.get_user_all_providers(uuid) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.get_user_provider_count(uuid)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.get_user_provider_count(p_user_id uuid)
 RETURNS TABLE(total_providers integer, providers text[])
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    RETURN QUERY
    SELECT 
        COUNT(*)::INTEGER,
        ARRAY_AGG(i.provider ORDER BY i.provider)
    FROM auth.identities i
    WHERE i.user_id = p_user_id;
END;
$function$
$fn$;
        ALTER FUNCTION tracker.get_user_provider_count(uuid) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.get_user_provider_count(uuid) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.get_user_provider_count(uuid) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('tracker.upsert_instance_assignment(text,text,text,inet,text,text,text,text,integer)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION tracker.upsert_instance_assignment(p_instance_id text, p_cluster_name text, p_hostname text DEFAULT NULL::text, p_pod_ip inet DEFAULT NULL::inet, p_node_name text DEFAULT NULL::text, p_namespace text DEFAULT 'discord'::text, p_bot_version text DEFAULT NULL::text, p_deployment_version text DEFAULT NULL::text, p_total_shards integer DEFAULT 2)
 RETURNS TABLE(instance_id text, cluster_name text, assigned_shard_id integer, total_shards integer, assignment_strategy text, is_new_assignment boolean)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    existing_assignment RECORD;
    shard_assignment RECORD;
    is_new BOOLEAN := FALSE;
BEGIN
    -- Check for existing assignment
    SELECT * INTO existing_assignment
    FROM tracker.cluster_management cm
    WHERE cm.instance_id = p_instance_id 
    AND cm.cluster_name = p_cluster_name;
    
    IF existing_assignment IS NOT NULL THEN
        -- Update existing assignment
        UPDATE tracker.cluster_management SET
            last_heartbeat = NOW(),
            status = 'active',
            hostname = COALESCE(p_hostname, hostname),
            pod_ip = COALESCE(p_pod_ip, pod_ip),
            node_name = COALESCE(p_node_name, node_name),
            namespace = COALESCE(p_namespace, namespace),
            bot_version = COALESCE(p_bot_version, bot_version),
            deployment_version = COALESCE(p_deployment_version, deployment_version),
            total_shards = p_total_shards
        WHERE instance_id = p_instance_id 
        AND cluster_name = p_cluster_name;
        
        -- Return existing assignment
        RETURN QUERY SELECT 
            p_instance_id,
            p_cluster_name,
            existing_assignment.shard_id,
            p_total_shards,
            'existing_assignment'::TEXT,
            FALSE;
    ELSE
        -- Get next available shard
        SELECT * INTO shard_assignment
        FROM tracker.get_next_available_shard(p_cluster_name, p_total_shards);
        
        -- Insert new assignment with conflict handling
        BEGIN
            INSERT INTO tracker.cluster_management (
                instance_id, cluster_name, shard_id, total_shards,
                hostname, pod_ip, node_name, namespace,
                bot_version, deployment_version,
                status, last_heartbeat
            ) VALUES (
                p_instance_id, p_cluster_name, shard_assignment.shard_id, p_total_shards,
                p_hostname, p_pod_ip, p_node_name, p_namespace,
                p_bot_version, p_deployment_version,
                'active', NOW()
            );
        EXCEPTION
            WHEN unique_violation THEN
                -- If shard is already assigned, take it over (assume old instance is dead)
                UPDATE tracker.cluster_management SET
                    instance_id = p_instance_id,
                    last_heartbeat = NOW(),
                    status = 'active',
                    hostname = p_hostname,
                    pod_ip = p_pod_ip,
                    node_name = p_node_name,
                    namespace = COALESCE(p_namespace, namespace),
                    bot_version = p_bot_version,
                    deployment_version = p_deployment_version,
                    total_shards = p_total_shards
                WHERE tracker.cluster_management.cluster_name = p_cluster_name 
                AND tracker.cluster_management.shard_id = shard_assignment.shard_id;
        END;
        
        -- Return new assignment
        RETURN QUERY SELECT 
            p_instance_id,
            p_cluster_name,
            shard_assignment.shard_id,
            p_total_shards,
            shard_assignment.assignment_strategy,
            TRUE;
    END IF;
END;
$function$
$fn$;
        ALTER FUNCTION tracker.upsert_instance_assignment(text,text,text,inet,text,text,text,text,integer) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION tracker.upsert_instance_assignment(text,text,text,inet,text,text,text,text,integer) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION tracker.upsert_instance_assignment(text,text,text,inet,text,text,text,text,integer) TO service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_trigger WHERE tgrelid = 'tracker.cluster_management'::regclass AND tgname = 'trigger_update_cluster_management_updated_at') THEN
        CREATE TRIGGER trigger_update_cluster_management_updated_at BEFORE UPDATE ON tracker.cluster_management FOR EACH ROW EXECUTE FUNCTION tracker.update_updated_at_column();
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_trigger WHERE tgrelid = 'profile.username'::regclass AND tgname = 'trg_username_before_ins_upd') THEN
        CREATE TRIGGER trg_username_before_ins_upd BEFORE INSERT OR UPDATE OF username ON profile.username FOR EACH ROW EXECUTE FUNCTION profile.trg_username_before_ins_upd();
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_trigger WHERE tgrelid = 'profile.username_reservation'::regclass AND tgname = 'trg_username_reservation_before_ins_upd') THEN
        CREATE TRIGGER trg_username_reservation_before_ins_upd BEFORE INSERT OR UPDATE ON profile.username_reservation FOR EACH ROW EXECUTE FUNCTION profile.trg_username_reservation_before_ins_upd();
    END IF;
END
$mig$;

-- Production's default privileges in tracker, profile and forgejo, the owners
-- of private and profile, and the owner and grants its hand-made dungeon
-- tables and public.bot_get_guild_token carry.
DO $mig$
DECLARE
    d RECORD;
BEGIN
    FOR d IN SELECT * FROM (VALUES
        ('postgres', 'tracker', 'r', 'TABLES', 'ALL'),
        ('postgres', 'tracker', 'S', 'SEQUENCES', 'ALL'),
        ('postgres', 'tracker', 'f', 'FUNCTIONS', 'EXECUTE'),
        ('supabase_admin', 'tracker', 'r', 'TABLES', 'ALL'),
        ('supabase_admin', 'tracker', 'S', 'SEQUENCES', 'ALL'),
        ('supabase_admin', 'tracker', 'f', 'FUNCTIONS', 'EXECUTE'),
        ('supabase_admin', 'profile', 'r', 'TABLES', 'ALL'),
        ('supabase_admin', 'forgejo', 'r', 'TABLES', 'SELECT'),
        ('supabase_admin', 'forgejo', 'S', 'SEQUENCES', 'USAGE')
    ) AS v(role, sch, kind, objs, priv) LOOP
        IF to_regnamespace(d.sch) IS NOT NULL AND NOT EXISTS (
            SELECT 1 FROM pg_default_acl a, unnest(a.defaclacl) x
             WHERE a.defaclrole = d.role::regrole AND a.defaclnamespace = d.sch::regnamespace
               AND a.defaclobjtype = d.kind::"char" AND x::text LIKE 'service_role=%'
        ) THEN
            EXECUTE format('ALTER DEFAULT PRIVILEGES FOR ROLE %I IN SCHEMA %I GRANT %s ON %s TO service_role',
                           d.role, d.sch, d.priv, d.objs);
        END IF;
    END LOOP;

    -- forgejo's service_role defaults are supabase_admin's on production, not postgres's.
    IF to_regnamespace('forgejo') IS NOT NULL AND EXISTS (
        SELECT 1 FROM pg_default_acl a, unnest(a.defaclacl) x
         WHERE a.defaclrole = 'postgres'::regrole AND a.defaclnamespace = 'forgejo'::regnamespace
           AND x::text LIKE 'service_role=%'
    ) THEN
        ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA forgejo REVOKE ALL ON TABLES FROM service_role;
        ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA forgejo REVOKE ALL ON SEQUENCES FROM service_role;
    END IF;

    IF to_regclass('discordsh.dungeon_runs') IS NOT NULL
       AND (SELECT relowner FROM pg_class WHERE oid = 'discordsh.dungeon_runs'::regclass) <> 'supabase_admin'::regrole THEN
        ALTER TABLE discordsh.dungeon_runs OWNER TO supabase_admin;
        REVOKE ALL ON TABLE discordsh.dungeon_runs FROM service_role;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE discordsh.dungeon_runs TO service_role;
        REVOKE ALL ON SEQUENCE discordsh.dungeon_runs_id_seq FROM service_role;
    END IF;
    IF to_regclass('discordsh.dungeon_profiles') IS NOT NULL
       AND (SELECT relowner FROM pg_class WHERE oid = 'discordsh.dungeon_profiles'::regclass) <> 'supabase_admin'::regrole THEN
        ALTER TABLE discordsh.dungeon_profiles OWNER TO supabase_admin;
        REVOKE ALL ON TABLE discordsh.dungeon_profiles FROM service_role;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE discordsh.dungeon_profiles TO service_role;
    END IF;

    IF (SELECT nspowner FROM pg_namespace WHERE nspname = 'private') <> 'supabase_admin'::regrole THEN
        ALTER SCHEMA private OWNER TO supabase_admin;
    END IF;
    IF (SELECT nspowner FROM pg_namespace WHERE nspname = 'profile') <> 'postgres'::regrole THEN
        ALTER SCHEMA profile OWNER TO postgres;
    END IF;

    IF to_regprocedure('public.bot_get_guild_token(text,text)') IS NOT NULL
       AND (SELECT proowner FROM pg_proc WHERE oid = 'public.bot_get_guild_token(text,text)'::regprocedure) <> 'supabase_admin'::regrole THEN
        ALTER FUNCTION public.bot_get_guild_token(text,text) OWNER TO supabase_admin;
        GRANT EXECUTE ON FUNCTION public.bot_get_guild_token(text,text) TO postgres;
    END IF;
END
$mig$;

NOTIFY pgrst, 'reload schema';

-- migrate:down

-- Nothing. On production these objects predate this migration, so a down that
-- dropped them would take live tables and their rows with it.

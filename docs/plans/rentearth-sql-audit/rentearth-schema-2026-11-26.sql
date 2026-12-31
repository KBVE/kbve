--
-- PostgreSQL database dump
--

\restrict pQSeCEIY8PZSZSBgf3yNAFhl22wxXRLb4SJYMhAsM1xdDRf36GYNAmiiXgqRaSg

-- Dumped from database version 17.12
-- Dumped by pg_dump version 17.12

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: rentearth; Type: SCHEMA; Schema: -; Owner: postgres
--

CREATE SCHEMA rentearth;


ALTER SCHEMA rentearth OWNER TO postgres;

--
-- Name: allocate_skill_point(uuid, uuid, text); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.allocate_skill_point(p_user_id uuid, p_character_id uuid, p_attribute text) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $_$
DECLARE
    v_current_points smallint;
    v_current_value smallint;
    v_new_value smallint;
    v_result json;
BEGIN
    -- Validate ownership: character must belong to the specified user
    IF NOT EXISTS (
        SELECT 1 FROM rentearth.character
        WHERE id = p_character_id AND user_id = p_user_id
    ) THEN
        RAISE EXCEPTION 'Character % does not belong to user %', p_character_id, p_user_id;
    END IF;

    -- Validate attribute name (8 core attributes)
    IF p_attribute NOT IN ('strength', 'agility', 'constitution', 'intelligence', 'wisdom', 'charisma', 'luck', 'faith') THEN
        RAISE EXCEPTION 'Invalid attribute: %', p_attribute;
    END IF;

    -- Get current unspent points
    SELECT unspent_skill_points INTO v_current_points
    FROM rentearth.character_stats
    WHERE character_id = p_character_id
    FOR UPDATE;

    IF v_current_points IS NULL THEN
        RAISE EXCEPTION 'Character not found: %', p_character_id;
    END IF;

    IF v_current_points < 1 THEN
        RAISE EXCEPTION 'No skill points available';
    END IF;

    -- Get current attribute value
    EXECUTE format('SELECT %I FROM rentearth.character_stats WHERE character_id = $1', p_attribute)
    INTO v_current_value
    USING p_character_id;

    IF v_current_value >= 100 THEN
        RAISE EXCEPTION 'Attribute % is already at maximum (100)', p_attribute;
    END IF;

    v_new_value := v_current_value + 1;

    -- Update attribute and deduct point
    EXECUTE format('
        UPDATE rentearth.character_stats
        SET %I = $1,
            unspent_skill_points = unspent_skill_points - 1,
            updated_at = timezone(''utc'', now())
        WHERE character_id = $2
    ', p_attribute)
    USING v_new_value, p_character_id;

    -- Recalculate derived stats
    PERFORM rentearth.recalculate_derived_stats(p_character_id);

    -- Return result
    SELECT json_build_object(
        'attribute', p_attribute,
        'old_value', v_current_value,
        'new_value', v_new_value,
        'remaining_points', v_current_points - 1
    ) INTO v_result;

    RETURN v_result;
END;
$_$;


ALTER FUNCTION rentearth.allocate_skill_point(p_user_id uuid, p_character_id uuid, p_attribute text) OWNER TO service_role;

--
-- Name: FUNCTION allocate_skill_point(p_user_id uuid, p_character_id uuid, p_attribute text); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.allocate_skill_point(p_user_id uuid, p_character_id uuid, p_attribute text) IS 'Allocate one skill point with ownership validation. Validates limits and recalculates derived stats.';


--
-- Name: create_character(uuid, integer, text, text, text, integer, real, real, real); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.create_character(p_user_id uuid, p_slot integer, p_first_name text, p_username text, p_archetype_slug text, p_visual_type integer DEFAULT 0, p_spawn_x real DEFAULT 0, p_spawn_y real DEFAULT 0, p_spawn_z real DEFAULT 0) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_character_id uuid;
    v_archetype_flags bigint;
    v_display_name text;
    v_result json;
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id is required';
    END IF;

    IF p_slot < 0 OR p_slot > 9 THEN
        RAISE EXCEPTION 'Invalid slot: must be 0-9';
    END IF;

    IF p_first_name IS NULL OR btrim(p_first_name) = '' THEN
        RAISE EXCEPTION 'Character first name cannot be empty';
    END IF;

    IF char_length(btrim(p_first_name)) > 32 THEN
        RAISE EXCEPTION 'Character first name too long (max 32 characters)';
    END IF;

    IF p_username IS NULL OR btrim(p_username) = '' THEN
        RAISE EXCEPTION 'Username is required for House naming';
    END IF;

    IF p_visual_type < 0 OR p_visual_type > 7 THEN
        RAISE EXCEPTION 'Invalid visual_type: must be 0-7';
    END IF;

    IF p_archetype_slug IS NULL OR btrim(p_archetype_slug) = '' THEN
        RAISE EXCEPTION 'Archetype slug cannot be empty';
    END IF;

    SELECT archetype_flags INTO v_archetype_flags
    FROM rentearth.archetypes
    WHERE slug = btrim(p_archetype_slug) AND is_active = true;

    IF v_archetype_flags IS NULL THEN
        RAISE EXCEPTION 'Invalid archetype: %', p_archetype_slug;
    END IF;

    IF EXISTS (
        SELECT 1 FROM rentearth.character
        WHERE user_id = p_user_id AND slot = p_slot
    ) THEN
        RAISE EXCEPTION 'Slot % is already in use', p_slot;
    END IF;

    INSERT INTO rentearth.character (
        user_id, slot, first_name,
        visual_type, behavior_flags, emotional_flags, archetype_flags
    )
    VALUES (
        p_user_id, p_slot, btrim(p_first_name),
        p_visual_type, 2, 1, v_archetype_flags
    )
    RETURNING id INTO v_character_id;

    INSERT INTO rentearth.character_stats (
        character_id, world_x, world_y, world_z,
        last_safe_x, last_safe_y, last_safe_z, last_login_at
    )
    VALUES (
        v_character_id, p_spawn_x, p_spawn_y, p_spawn_z,
        p_spawn_x, p_spawn_y, p_spawn_z, timezone('utc', now())
    );

    INSERT INTO rentearth.inventory (character_id) VALUES (v_character_id);
    INSERT INTO rentearth.character_state (character_id) VALUES (v_character_id);
    INSERT INTO rentearth.character_progress (character_id) VALUES (v_character_id);
    INSERT INTO rentearth.character_progress_state (character_id) VALUES (v_character_id);
    INSERT INTO rentearth.character_appearance (character_id) VALUES (v_character_id);

    -- Construct display name: "first_name of Haus username"
    v_display_name := btrim(p_first_name) || ' of Haus ' || btrim(p_username);

    SELECT json_build_object(
        'id', c.id, 'slot', c.slot,
        'first_name', c.first_name,
        'username', btrim(p_username),
        'display_name', v_display_name,
        'visual_type', c.visual_type, 'behavior_flags', c.behavior_flags,
        'emotional_flags', c.emotional_flags, 'archetype_flags', c.archetype_flags,
        'level', c.level, 'experience', c.experience,
        'world_x', cs.world_x, 'world_y', cs.world_y, 'world_z', cs.world_z,
        'created_at', c.created_at
    ) INTO v_result
    FROM rentearth.character c
    JOIN rentearth.character_stats cs ON cs.character_id = c.id
    WHERE c.id = v_character_id;

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.create_character(p_user_id uuid, p_slot integer, p_first_name text, p_username text, p_archetype_slug text, p_visual_type integer, p_spawn_x real, p_spawn_y real, p_spawn_z real) OWNER TO service_role;

--
-- Name: FUNCTION create_character(p_user_id uuid, p_slot integer, p_first_name text, p_username text, p_archetype_slug text, p_visual_type integer, p_spawn_x real, p_spawn_y real, p_spawn_z real); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.create_character(p_user_id uuid, p_slot integer, p_first_name text, p_username text, p_archetype_slug text, p_visual_type integer, p_spawn_x real, p_spawn_y real, p_spawn_z real) IS 'Create a new character with House naming system. Display name: "first_name of Haus username". Called by Axum with service_role.';


--
-- Name: delete_character(uuid, integer); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.delete_character(p_user_id uuid, p_slot integer) RETURNS boolean
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_deleted_count integer;
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id is required';
    END IF;

    IF p_slot < 0 OR p_slot > 9 THEN
        RAISE EXCEPTION 'Invalid slot: must be 0-9';
    END IF;

    DELETE FROM rentearth.character
    WHERE user_id = p_user_id AND slot = p_slot;

    GET DIAGNOSTICS v_deleted_count = ROW_COUNT;

    RETURN v_deleted_count > 0;
END;
$$;


ALTER FUNCTION rentearth.delete_character(p_user_id uuid, p_slot integer) OWNER TO service_role;

--
-- Name: FUNCTION delete_character(p_user_id uuid, p_slot integer); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.delete_character(p_user_id uuid, p_slot integer) IS 'Delete a character by user_id and slot. Called by Axum with service_role.';


--
-- Name: get_appearance(uuid, uuid); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.get_appearance(p_user_id uuid, p_character_id uuid) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_result json;
BEGIN
    -- Validate ownership: character must belong to the specified user
    IF NOT EXISTS (
        SELECT 1 FROM rentearth.character
        WHERE id = p_character_id AND user_id = p_user_id
    ) THEN
        RAISE EXCEPTION 'Character % does not belong to user %', p_character_id, p_user_id;
    END IF;

    SELECT json_build_object(
        'skin_color', a.skin_color,
        'body_type', a.body_type,
        'body_height', a.body_height,
        'face_shape', a.face_shape,
        'eye_color', a.eye_color,
        'eye_shape', a.eye_shape,
        'eyebrow_style', a.eyebrow_style,
        'eyebrow_color', a.eyebrow_color,
        'nose_style', a.nose_style,
        'mouth_style', a.mouth_style,
        'hair_style', a.hair_style,
        'hair_color', a.hair_color,
        'facial_hair_style', a.facial_hair_style,
        'facial_hair_color', a.facial_hair_color,
        'scar_style', a.scar_style,
        'tattoo_style', a.tattoo_style,
        'tattoo_color', a.tattoo_color,
        'accessory_1', a.accessory_1,
        'accessory_2', a.accessory_2,
        'voice_type', a.voice_type
    ) INTO v_result
    FROM rentearth.character_appearance a
    WHERE a.character_id = p_character_id;

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.get_appearance(p_user_id uuid, p_character_id uuid) OWNER TO service_role;

--
-- Name: FUNCTION get_appearance(p_user_id uuid, p_character_id uuid); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.get_appearance(p_user_id uuid, p_character_id uuid) IS 'Get character appearance with ownership validation. Called by Axum with service_role.';


--
-- Name: get_character_full_for_profile(uuid, uuid); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.get_character_full_for_profile(p_user_id uuid, p_character_id uuid) RETURNS TABLE(id uuid, slot smallint, first_name text, visual_type integer, archetype_flags bigint, level integer, experience bigint, gold bigint, current_zone text, health_current integer, health_max integer, last_login_at timestamp with time zone, total_playtime_seconds bigint, created_at timestamp with time zone, world_x real, world_y real, world_z real, rotation_yaw real, strength integer, agility integer, constitution integer, intelligence integer, wisdom integer, charisma integer, luck integer, faith integer, unspent_skill_points integer, mana_current integer, mana_max integer, stamina_current integer, stamina_max integer, attack_power integer, spell_power integer, defense integer, magic_resist integer, speed real, crit_chance real, crit_damage real, combat_rating integer, skin_color smallint, body_type smallint, body_height smallint, face_shape smallint, eye_color smallint, eye_shape smallint, eyebrow_style smallint, eyebrow_color smallint, nose_style smallint, mouth_style smallint, hair_style smallint, hair_color smallint, facial_hair_style smallint, facial_hair_color smallint, scar_style smallint, tattoo_style smallint, voice_type smallint)
    LANGUAGE sql STABLE SECURITY DEFINER
    SET search_path TO ''
    AS $$
    SELECT
        -- Summary
        c.id,
        c.slot,
        c.first_name,
        c.visual_type,
        c.archetype_flags,
        c.level,
        c.experience,
        COALESCE(i.gold, 0)::bigint AS gold,
        COALESCE(cs.current_zone, 'starting_area') AS current_zone,
        COALESCE(cs.health_current, 100) AS health_current,
        COALESCE(cs.health_max, 100) AS health_max,
        cs.last_login_at,
        EXTRACT(EPOCH FROM COALESCE(cs.total_playtime, INTERVAL '0 seconds'))::bigint AS total_playtime_seconds,
        c.created_at,
        -- Position
        COALESCE(cs.world_x, 0.0) AS world_x,
        COALESCE(cs.world_y, 0.0) AS world_y,
        COALESCE(cs.world_z, 0.0) AS world_z,
        COALESCE(cs.rotation_yaw, 0.0) AS rotation_yaw,
        -- Core stats
        COALESCE(cs.strength, 10) AS strength,
        COALESCE(cs.agility, 10) AS agility,
        COALESCE(cs.constitution, 10) AS constitution,
        COALESCE(cs.intelligence, 10) AS intelligence,
        COALESCE(cs.wisdom, 10) AS wisdom,
        COALESCE(cs.charisma, 10) AS charisma,
        COALESCE(cs.luck, 10) AS luck,
        COALESCE(cs.faith, 10) AS faith,
        COALESCE(cs.unspent_skill_points, 0) AS unspent_skill_points,
        -- Derived stats
        COALESCE(cs.mana_current, 100) AS mana_current,
        COALESCE(cs.mana_max, 100) AS mana_max,
        COALESCE(cs.stamina_current, 100) AS stamina_current,
        COALESCE(cs.stamina_max, 100) AS stamina_max,
        COALESCE(cs.attack_power, 10) AS attack_power,
        COALESCE(cs.spell_power, 10) AS spell_power,
        COALESCE(cs.defense, 10) AS defense,
        COALESCE(cs.magic_resist, 10) AS magic_resist,
        COALESCE(cs.speed, 5.0) AS speed,
        COALESCE(cs.crit_chance, 0.05) AS crit_chance,
        COALESCE(cs.crit_damage, 1.5) AS crit_damage,
        COALESCE(cs.combat_rating, 0) AS combat_rating,
        -- Appearance
        COALESCE(ca.skin_color, 0) AS skin_color,
        COALESCE(ca.body_type, 0) AS body_type,
        COALESCE(ca.body_height, 50) AS body_height,
        COALESCE(ca.face_shape, 0) AS face_shape,
        COALESCE(ca.eye_color, 0) AS eye_color,
        COALESCE(ca.eye_shape, 0) AS eye_shape,
        COALESCE(ca.eyebrow_style, 0) AS eyebrow_style,
        COALESCE(ca.eyebrow_color, 0) AS eyebrow_color,
        COALESCE(ca.nose_style, 0) AS nose_style,
        COALESCE(ca.mouth_style, 0) AS mouth_style,
        COALESCE(ca.hair_style, 0) AS hair_style,
        COALESCE(ca.hair_color, 0) AS hair_color,
        COALESCE(ca.facial_hair_style, 0) AS facial_hair_style,
        COALESCE(ca.facial_hair_color, 0) AS facial_hair_color,
        COALESCE(ca.scar_style, 0) AS scar_style,
        COALESCE(ca.tattoo_style, 0) AS tattoo_style,
        COALESCE(ca.voice_type, 0) AS voice_type
    FROM rentearth.character c
    LEFT JOIN rentearth.character_stats cs ON cs.character_id = c.id
    LEFT JOIN rentearth.inventory i ON i.character_id = c.id
    LEFT JOIN rentearth.character_appearance ca ON ca.character_id = c.id
    WHERE c.id = p_character_id
      AND c.user_id = p_user_id;  -- Ownership validation
$$;


ALTER FUNCTION rentearth.get_character_full_for_profile(p_user_id uuid, p_character_id uuid) OWNER TO service_role;

--
-- Name: FUNCTION get_character_full_for_profile(p_user_id uuid, p_character_id uuid); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.get_character_full_for_profile(p_user_id uuid, p_character_id uuid) IS 'Get full character data for KBVE.com profile active character display. Validates ownership via p_user_id.';


--
-- Name: get_characters_for_profile(uuid); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.get_characters_for_profile(p_user_id uuid) RETURNS TABLE(id uuid, slot smallint, first_name text, visual_type integer, archetype_flags bigint, level integer, experience bigint, gold bigint, current_zone text, health_current integer, health_max integer, last_login_at timestamp with time zone, total_playtime_seconds bigint, created_at timestamp with time zone)
    LANGUAGE sql STABLE SECURITY DEFINER
    SET search_path TO ''
    AS $$
    SELECT
        c.id,
        c.slot,
        c.first_name,
        c.visual_type,
        c.archetype_flags,
        c.level,
        c.experience,
        COALESCE(i.gold, 0)::bigint AS gold,
        COALESCE(cs.current_zone, 'starting_area') AS current_zone,
        COALESCE(cs.health_current, 100) AS health_current,
        COALESCE(cs.health_max, 100) AS health_max,
        cs.last_login_at,
        EXTRACT(EPOCH FROM COALESCE(cs.total_playtime, INTERVAL '0 seconds'))::bigint AS total_playtime_seconds,
        c.created_at
    FROM rentearth.character c
    LEFT JOIN rentearth.character_stats cs ON cs.character_id = c.id
    LEFT JOIN rentearth.inventory i ON i.character_id = c.id
    WHERE c.user_id = p_user_id
    ORDER BY c.slot;
$$;


ALTER FUNCTION rentearth.get_characters_for_profile(p_user_id uuid) OWNER TO service_role;

--
-- Name: FUNCTION get_characters_for_profile(p_user_id uuid); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.get_characters_for_profile(p_user_id uuid) IS 'Get character summaries for KBVE.com profile caching. Returns flat table for easy Rust deserialization.';


--
-- Name: get_chunk_modifications(uuid, integer[]); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.get_chunk_modifications(p_world_id uuid, p_chunk_coords integer[]) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_result json;
BEGIN
    IF p_world_id IS NULL OR p_chunk_coords IS NULL THEN
        RETURN '[]'::json;
    END IF;

    -- Convert array to coordinate pairs and query
    SELECT COALESCE(json_agg(
        json_build_object(
            'chunk_x', cm.chunk_x,
            'chunk_z', cm.chunk_z,
            'mod_data', encode(cm.mod_data, 'base64'),
            'modified_at', cm.modified_at
        )
    ), '[]'::json) INTO v_result
    FROM rentearth.chunk_modifications cm
    WHERE cm.world_id = p_world_id
      AND EXISTS (
          SELECT 1
          FROM generate_series(1, array_length(p_chunk_coords, 1), 2) AS i
          WHERE cm.chunk_x = p_chunk_coords[i]
            AND cm.chunk_z = p_chunk_coords[i + 1]
      );

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.get_chunk_modifications(p_world_id uuid, p_chunk_coords integer[]) OWNER TO service_role;

--
-- Name: FUNCTION get_chunk_modifications(p_world_id uuid, p_chunk_coords integer[]); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.get_chunk_modifications(p_world_id uuid, p_chunk_coords integer[]) IS 'Load terrain modifications for specified chunks. Returns only chunks that have modifications.';


--
-- Name: get_item(text); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.get_item(p_slug text) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_result json;
BEGIN
    SELECT json_build_object(
        'id', i.id,
        'slug', i.slug,
        'display_name', i.display_name,
        'description', i.description,
        'category', i.category,
        'rarity', i.rarity,
        'bind_type', i.bind_type,
        'max_stack', i.max_stack,
        'is_tradeable', i.is_tradeable,
        'equipment_slot', i.equipment_slot,
        'required_level', i.required_level,
        'required_archetype_flags', i.required_archetype_flags,
        'base_attack', i.base_attack,
        'base_defense', i.base_defense,
        'base_health', i.base_health,
        'base_mana', i.base_mana,
        'base_speed', i.base_speed,
        'base_durability', i.base_durability,
        'socket_count', i.socket_count,
        'cooldown_ms', i.cooldown_ms,
        'use_effect_id', i.use_effect_id,
        'buy_price', i.buy_price,
        'sell_price', i.sell_price,
        'icon_path', i.icon_path,
        'prefab_path', i.prefab_path,
        'mesh_path', i.mesh_path,
        'version', i.version
    ) INTO v_result
    FROM rentearth.item_definitions i
    WHERE i.slug = p_slug AND i.is_active = true;

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.get_item(p_slug text) OWNER TO service_role;

--
-- Name: FUNCTION get_item(p_slug text); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.get_item(p_slug text) IS 'Get item definition by slug.';


--
-- Name: get_world_config(uuid); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.get_world_config(p_world_id uuid DEFAULT NULL::uuid) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_result json;
BEGIN
    -- If no world_id provided, get the first (default) world
    IF p_world_id IS NULL THEN
        SELECT w.world_id INTO p_world_id
        FROM rentearth.world_config w
        ORDER BY w.created_at ASC
        LIMIT 1;
    END IF;

    IF p_world_id IS NULL THEN
        RETURN NULL;
    END IF;

    SELECT json_build_object(
        'world_id', w.world_id,
        'world_seed', w.world_seed,
        'terrain_config', encode(w.terrain_config, 'base64'),
        'chunk_size', w.chunk_size,
        'world_bounds', w.world_bounds,
        'created_at', w.created_at
    ) INTO v_result
    FROM rentearth.world_config w
    WHERE w.world_id = p_world_id;

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.get_world_config(p_world_id uuid) OWNER TO service_role;

--
-- Name: FUNCTION get_world_config(p_world_id uuid); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.get_world_config(p_world_id uuid) IS 'Load world terrain configuration. Returns base64-encoded proto for terrain_config.';


--
-- Name: grant_skill_points_on_levelup(); Type: FUNCTION; Schema: rentearth; Owner: supabase_admin
--

CREATE FUNCTION rentearth.grant_skill_points_on_levelup() RETURNS trigger
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_levels_gained integer;
BEGIN
    -- Calculate levels gained (1 point per level)
    v_levels_gained := NEW.level - OLD.level;

    IF v_levels_gained > 0 THEN
        UPDATE rentearth.character_stats
        SET unspent_skill_points = unspent_skill_points + v_levels_gained,
            updated_at = timezone('utc', now())
        WHERE character_id = NEW.id;

        -- Recalculate derived stats for new level
        PERFORM rentearth.recalculate_derived_stats(NEW.id);
    END IF;

    RETURN NEW;
END;
$$;


ALTER FUNCTION rentearth.grant_skill_points_on_levelup() OWNER TO supabase_admin;

--
-- Name: FUNCTION grant_skill_points_on_levelup(); Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON FUNCTION rentearth.grant_skill_points_on_levelup() IS 'Trigger function: Grants 1 skill point per level gained and recalculates derived stats.';


--
-- Name: list_archetypes(); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.list_archetypes() RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_result json;
BEGIN
    SELECT COALESCE(json_agg(
        json_build_object(
            'id', a.id, 'slug', a.slug, 'description', a.description,
            'archetype_flags', a.archetype_flags, 'unlock_flags', a.unlock_flags,
            'companion_slugs', a.companion_slugs, 'sort_order', a.sort_order, 'version', a.version,
            'base_stats', encode(COALESCE(s.base_stats, '\x'::bytea), 'base64'),
            'stat_growth', encode(COALESCE(s.stat_growth, '\x'::bytea), 'base64'),
            'prefab_local', COALESCE(s.prefab_local, ''),
            'prefab_network', COALESCE(s.prefab_network, ''),
            'icon_reference', COALESCE(s.icon_reference, '')
        ) ORDER BY a.sort_order, a.slug
    ), '[]'::json) INTO v_result
    FROM rentearth.archetypes a
    LEFT JOIN rentearth.archetype_states s ON s.archetype_id = a.id
    WHERE a.is_active = true;

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.list_archetypes() OWNER TO service_role;

--
-- Name: FUNCTION list_archetypes(); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.list_archetypes() IS 'List all active archetypes for character creation.';


--
-- Name: list_characters(uuid, text); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.list_characters(p_user_id uuid, p_username text) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_result json;
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id is required';
    END IF;

    IF p_username IS NULL OR btrim(p_username) = '' THEN
        RAISE EXCEPTION 'Username is required for House naming';
    END IF;

    SELECT COALESCE(json_agg(
        json_build_object(
            'id', c.id, 'slot', c.slot,
            'first_name', c.first_name,
            'username', btrim(p_username),
            'display_name', c.first_name || ' of Haus ' || btrim(p_username),
            'visual_type', c.visual_type, 'behavior_flags', c.behavior_flags,
            'emotional_flags', c.emotional_flags, 'archetype_flags', c.archetype_flags,
            'level', c.level, 'experience', c.experience, 'gold', COALESCE(i.gold, 0),
            'current_zone', COALESCE(cs.current_zone, 'starting_area'),
            'health_current', COALESCE(cs.health_current, 100), 'health_max', COALESCE(cs.health_max, 100),
            'last_login_at', cs.last_login_at, 'total_playtime', cs.total_playtime,
            'created_at', c.created_at, 'updated_at', c.updated_at
        ) ORDER BY c.slot
    ), '[]'::json) INTO v_result
    FROM rentearth.character c
    LEFT JOIN rentearth.inventory i ON i.character_id = c.id
    LEFT JOIN rentearth.character_stats cs ON cs.character_id = c.id
    WHERE c.user_id = p_user_id;

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.list_characters(p_user_id uuid, p_username text) OWNER TO service_role;

--
-- Name: FUNCTION list_characters(p_user_id uuid, p_username text); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.list_characters(p_user_id uuid, p_username text) IS 'List all characters for character select with House naming. Called by Axum with service_role.';


--
-- Name: list_items(smallint, smallint); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.list_items(p_category smallint DEFAULT NULL::smallint, p_equipment_slot smallint DEFAULT NULL::smallint) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_result json;
BEGIN
    SELECT COALESCE(json_agg(
        json_build_object(
            'id', i.id,
            'slug', i.slug,
            'display_name', i.display_name,
            'description', i.description,
            'category', i.category,
            'rarity', i.rarity,
            'bind_type', i.bind_type,
            'max_stack', i.max_stack,
            'is_tradeable', i.is_tradeable,
            'equipment_slot', i.equipment_slot,
            'required_level', i.required_level,
            'required_archetype_flags', i.required_archetype_flags,
            'base_attack', i.base_attack,
            'base_defense', i.base_defense,
            'base_health', i.base_health,
            'base_mana', i.base_mana,
            'base_speed', i.base_speed,
            'base_durability', i.base_durability,
            'socket_count', i.socket_count,
            'cooldown_ms', i.cooldown_ms,
            'use_effect_id', i.use_effect_id,
            'buy_price', i.buy_price,
            'sell_price', i.sell_price,
            'icon_path', i.icon_path,
            'prefab_path', i.prefab_path,
            'mesh_path', i.mesh_path,
            'version', i.version
        ) ORDER BY i.category, i.slug
    ), '[]'::json) INTO v_result
    FROM rentearth.item_definitions i
    WHERE i.is_active = true
      AND (p_category IS NULL OR i.category = p_category)
      AND (p_equipment_slot IS NULL OR i.equipment_slot = p_equipment_slot);

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.list_items(p_category smallint, p_equipment_slot smallint) OWNER TO service_role;

--
-- Name: FUNCTION list_items(p_category smallint, p_equipment_slot smallint); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.list_items(p_category smallint, p_equipment_slot smallint) IS 'List all active items, optionally filtered by category or equipment slot.';


--
-- Name: load_character(uuid, integer, text); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.load_character(p_user_id uuid, p_slot integer, p_username text) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_result json;
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id is required';
    END IF;

    IF p_slot < 0 OR p_slot > 9 THEN
        RAISE EXCEPTION 'Invalid slot: must be 0-9';
    END IF;

    IF p_username IS NULL OR btrim(p_username) = '' THEN
        RAISE EXCEPTION 'Username is required for House naming';
    END IF;

    SELECT json_build_object(
        'id', c.id, 'user_id', c.user_id, 'slot', c.slot,
        'first_name', c.first_name,
        'username', btrim(p_username),
        'display_name', c.first_name || ' of Haus ' || btrim(p_username),
        'visual_type', c.visual_type, 'behavior_flags', c.behavior_flags,
        'emotional_flags', c.emotional_flags, 'archetype_flags', c.archetype_flags,
        'level', c.level, 'experience', c.experience,
        'created_at', c.created_at, 'updated_at', c.updated_at,
        'stats', json_build_object(
            'world_x', COALESCE(cs.world_x, 0), 'world_y', COALESCE(cs.world_y, 0),
            'world_z', COALESCE(cs.world_z, 0), 'rotation_yaw', COALESCE(cs.rotation_yaw, 0),
            'last_safe_x', COALESCE(cs.last_safe_x, 0), 'last_safe_y', COALESCE(cs.last_safe_y, 0),
            'last_safe_z', COALESCE(cs.last_safe_z, 0),
            'health_current', COALESCE(cs.health_current, 100), 'health_max', COALESCE(cs.health_max, 100),
            'mana_current', COALESCE(cs.mana_current, 100), 'mana_max', COALESCE(cs.mana_max, 100),
            'stamina_current', COALESCE(cs.stamina_current, 100), 'stamina_max', COALESCE(cs.stamina_max, 100),
            'attack_power', COALESCE(cs.attack_power, 10), 'defense', COALESCE(cs.defense, 10),
            'speed', COALESCE(cs.speed, 5.0), 'current_zone', COALESCE(cs.current_zone, 'starting_area'),
            'last_login_at', cs.last_login_at, 'total_playtime', cs.total_playtime
        ),
        'inventory', json_build_object(
            'items_proto', encode(COALESCE(i.items_proto, '\x'::bytea), 'base64'),
            'gold', COALESCE(i.gold, 0), 'last_revision', COALESCE(i.last_revision, 0)
        ),
        'state', json_build_object(
            'state_proto', encode(COALESCE(cst.state_proto, '\x'::bytea), 'base64'),
            'session_revision', COALESCE(cst.session_revision, 0)
        ),
        'progression', json_build_object(
            'story_flags', COALESCE(cp.story_flags, 0), 'dialogue_flags', COALESCE(cp.dialogue_flags, 0),
            'tutorial_flags', COALESCE(cp.tutorial_flags, 0), 'achievement_flags', COALESCE(cp.achievement_flags, 0),
            'rep_farmers', COALESCE(cp.rep_farmers, 0), 'rep_merchants', COALESCE(cp.rep_merchants, 0),
            'rep_explorers', COALESCE(cp.rep_explorers, 0), 'rep_craftsmen', COALESCE(cp.rep_craftsmen, 0)
        ),
        'progression_state', json_build_object(
            'dialogue_history', encode(COALESCE(cps.dialogue_history, '\x'::bytea), 'base64'),
            'reputation_data', encode(COALESCE(cps.reputation_data, '\x'::bytea), 'base64'),
            'quest_state', encode(COALESCE(cps.quest_state, '\x'::bytea), 'base64'),
            'npc_storylines', encode(COALESCE(cps.npc_storylines, '\x'::bytea), 'base64')
        )
    ) INTO v_result
    FROM rentearth.character c
    LEFT JOIN rentearth.character_stats cs ON cs.character_id = c.id
    LEFT JOIN rentearth.inventory i ON i.character_id = c.id
    LEFT JOIN rentearth.character_state cst ON cst.character_id = c.id
    LEFT JOIN rentearth.character_progress cp ON cp.character_id = c.id
    LEFT JOIN rentearth.character_progress_state cps ON cps.character_id = c.id
    WHERE c.user_id = p_user_id AND c.slot = p_slot;

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.load_character(p_user_id uuid, p_slot integer, p_username text) OWNER TO service_role;

--
-- Name: FUNCTION load_character(p_user_id uuid, p_slot integer, p_username text); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.load_character(p_user_id uuid, p_slot integer, p_username text) IS 'Load character data with House naming. Returns first_name, username, and display_name. Called by Axum with service_role.';


--
-- Name: load_party(uuid, text, integer); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.load_party(p_user_id uuid, p_username text, p_primary_slot integer DEFAULT NULL::integer) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_result json;
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id is required';
    END IF;

    IF p_username IS NULL OR btrim(p_username) = '' THEN
        RAISE EXCEPTION 'Username is required for House naming';
    END IF;

    IF p_primary_slot IS NOT NULL AND p_primary_slot BETWEEN 0 AND 9 THEN
        UPDATE rentearth.character_stats cs
        SET last_login_at = timezone('utc', now())
        FROM rentearth.character c
        WHERE c.id = cs.character_id AND c.user_id = p_user_id AND c.slot = p_primary_slot;
    END IF;

    SELECT COALESCE(json_agg(
        json_build_object(
            'id', c.id, 'user_id', c.user_id, 'slot', c.slot,
            'first_name', c.first_name,
            'username', btrim(p_username),
            'display_name', c.first_name || ' of Haus ' || btrim(p_username),
            'visual_type', c.visual_type, 'behavior_flags', c.behavior_flags,
            'emotional_flags', c.emotional_flags, 'archetype_flags', c.archetype_flags,
            'level', c.level, 'experience', c.experience,
            'created_at', c.created_at, 'updated_at', c.updated_at,
            'stats', json_build_object(
                'world_x', COALESCE(cs.world_x, 0), 'world_y', COALESCE(cs.world_y, 0),
                'world_z', COALESCE(cs.world_z, 0), 'rotation_yaw', COALESCE(cs.rotation_yaw, 0),
                'last_safe_x', COALESCE(cs.last_safe_x, 0), 'last_safe_y', COALESCE(cs.last_safe_y, 0),
                'last_safe_z', COALESCE(cs.last_safe_z, 0),
                'health_current', COALESCE(cs.health_current, 100), 'health_max', COALESCE(cs.health_max, 100),
                'mana_current', COALESCE(cs.mana_current, 100), 'mana_max', COALESCE(cs.mana_max, 100),
                'stamina_current', COALESCE(cs.stamina_current, 100), 'stamina_max', COALESCE(cs.stamina_max, 100),
                'attack_power', COALESCE(cs.attack_power, 10), 'defense', COALESCE(cs.defense, 10),
                'speed', COALESCE(cs.speed, 5.0), 'current_zone', COALESCE(cs.current_zone, 'starting_area'),
                'last_login_at', cs.last_login_at, 'total_playtime', cs.total_playtime
            ),
            'inventory', json_build_object(
                'items_proto', encode(COALESCE(i.items_proto, '\x'::bytea), 'base64'),
                'gold', COALESCE(i.gold, 0), 'last_revision', COALESCE(i.last_revision, 0)
            ),
            'state', json_build_object(
                'state_proto', encode(COALESCE(cst.state_proto, '\x'::bytea), 'base64'),
                'session_revision', COALESCE(cst.session_revision, 0)
            ),
            'progression', json_build_object(
                'story_flags', COALESCE(cp.story_flags, 0), 'dialogue_flags', COALESCE(cp.dialogue_flags, 0),
                'tutorial_flags', COALESCE(cp.tutorial_flags, 0), 'achievement_flags', COALESCE(cp.achievement_flags, 0),
                'rep_farmers', COALESCE(cp.rep_farmers, 0), 'rep_merchants', COALESCE(cp.rep_merchants, 0),
                'rep_explorers', COALESCE(cp.rep_explorers, 0), 'rep_craftsmen', COALESCE(cp.rep_craftsmen, 0)
            ),
            'progression_state', json_build_object(
                'dialogue_history', encode(COALESCE(cps.dialogue_history, '\x'::bytea), 'base64'),
                'reputation_data', encode(COALESCE(cps.reputation_data, '\x'::bytea), 'base64'),
                'quest_state', encode(COALESCE(cps.quest_state, '\x'::bytea), 'base64'),
                'npc_storylines', encode(COALESCE(cps.npc_storylines, '\x'::bytea), 'base64')
            )
        ) ORDER BY c.slot
    ), '[]'::json) INTO v_result
    FROM rentearth.character c
    LEFT JOIN rentearth.character_stats cs ON cs.character_id = c.id
    LEFT JOIN rentearth.inventory i ON i.character_id = c.id
    LEFT JOIN rentearth.character_state cst ON cst.character_id = c.id
    LEFT JOIN rentearth.character_progress cp ON cp.character_id = c.id
    LEFT JOIN rentearth.character_progress_state cps ON cps.character_id = c.id
    WHERE c.user_id = p_user_id;

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.load_party(p_user_id uuid, p_username text, p_primary_slot integer) OWNER TO service_role;

--
-- Name: FUNCTION load_party(p_user_id uuid, p_username text, p_primary_slot integer); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.load_party(p_user_id uuid, p_username text, p_primary_slot integer) IS 'Load all characters for party system with House naming. Returns first_name, username, display_name. Called by Axum.';


--
-- Name: recalculate_derived_stats(uuid); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.recalculate_derived_stats(p_character_id uuid) RETURNS void
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_str smallint;
    v_agi smallint;
    v_con smallint;
    v_int smallint;
    v_wis smallint;
    v_cha smallint;
    v_lck smallint;
    v_fth smallint;
BEGIN
    -- Fetch current attributes (8 core attributes - level not needed for formulas)
    SELECT cs.strength, cs.agility, cs.constitution,
           cs.intelligence, cs.wisdom, cs.charisma,
           cs.luck, cs.faith
    INTO v_str, v_agi, v_con, v_int, v_wis, v_cha, v_lck, v_fth
    FROM rentearth.character_stats cs
    WHERE cs.character_id = p_character_id;

    IF v_str IS NULL THEN
        RAISE EXCEPTION 'Character not found: %', p_character_id;
    END IF;

    -- Update all derived stats (formulas match C# CharacterStatsData)
    UPDATE rentearth.character_stats
    SET
        -- Vital stats (no level scaling - level gives points to allocate)
        health_max = (v_con * 10) + v_fth,
        mana_max = (v_int * 8) + (v_wis * 2),
        stamina_max = (v_con * 5) + (v_agi * 3),

        -- Combat stats (gear bonuses added separately by Axum)
        attack_power = v_str * 2,
        spell_power = FLOOR(v_int * 2.5 + v_wis * 0.5)::integer,
        defense = v_con + FLOOR(v_str * 0.5)::integer,
        magic_resist = FLOOR(v_wis * 1.5 + v_fth * 0.5)::integer,
        speed = 5.0 + (v_agi * 0.05),

        -- Utility stats (percentages)
        crit_chance = 5.0 + (v_agi * 0.2) + (v_lck * 0.15),
        crit_damage = 150.0 + v_str,
        cooldown_reduction = v_wis * 0.5,
        dodge_chance = 2.0 + (v_agi * 0.15) + (v_lck * 0.1),

        -- Faith & Luck stats
        healing_power = (v_fth * 2) + FLOOR(v_wis * 0.5)::integer,
        holy_damage = FLOOR(v_fth * 1.5)::integer,
        buff_duration = 100.0 + (v_cha * 0.5),  -- CHA affects buff duration
        debuff_resist = 5.0 + (v_wis * 0.3) + (v_fth * 0.2),
        loot_bonus = v_lck * 0.5,
        rare_find = v_lck * 0.3,
        crafting_quality = (v_int * 0.4) + (v_lck * 0.1),

        -- Combat rating (no level scaling - purely attribute based)
        combat_rating = (v_str + v_agi + v_con + v_int + v_wis + v_cha + v_lck + v_fth - 80) * 2,

        updated_at = timezone('utc', now())
    WHERE character_id = p_character_id;
END;
$$;


ALTER FUNCTION rentearth.recalculate_derived_stats(p_character_id uuid) OWNER TO service_role;

--
-- Name: FUNCTION recalculate_derived_stats(p_character_id uuid); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.recalculate_derived_stats(p_character_id uuid) IS 'Recalculate all derived stats from core attributes and level. Called after allocations or level ups.';


--
-- Name: respec_attributes(uuid, uuid, bigint); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.respec_attributes(p_user_id uuid, p_character_id uuid, p_gold_cost bigint DEFAULT 1000) RETURNS json
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_current_gold bigint;
    v_level integer;
    v_points_to_return integer;
    v_result json;
BEGIN
    -- Validate ownership: character must belong to the specified user
    IF NOT EXISTS (
        SELECT 1 FROM rentearth.character
        WHERE id = p_character_id AND user_id = p_user_id
    ) THEN
        RAISE EXCEPTION 'Character % does not belong to user %', p_character_id, p_user_id;
    END IF;

    -- Check gold
    SELECT gold INTO v_current_gold
    FROM rentearth.inventory
    WHERE character_id = p_character_id
    FOR UPDATE;

    IF v_current_gold IS NULL THEN
        RAISE EXCEPTION 'Character inventory not found';
    END IF;

    IF v_current_gold < p_gold_cost THEN
        RAISE EXCEPTION 'Insufficient gold. Need %, have %', p_gold_cost, v_current_gold;
    END IF;

    -- Get character level
    SELECT level INTO v_level
    FROM rentearth.character
    WHERE id = p_character_id;

    IF v_level IS NULL THEN
        RAISE EXCEPTION 'Character not found';
    END IF;

    -- Calculate points to return: 20 bonus + level
    v_points_to_return := 20 + v_level;

    -- Deduct gold
    UPDATE rentearth.inventory
    SET gold = gold - p_gold_cost,
        updated_at = timezone('utc', now())
    WHERE character_id = p_character_id;

    -- Reset all 8 attributes to base 10 and return all points
    UPDATE rentearth.character_stats
    SET strength = 10,
        agility = 10,
        constitution = 10,
        intelligence = 10,
        wisdom = 10,
        charisma = 10,
        luck = 10,
        faith = 10,
        unspent_skill_points = v_points_to_return,
        updated_at = timezone('utc', now())
    WHERE character_id = p_character_id;

    -- Recalculate derived stats
    PERFORM rentearth.recalculate_derived_stats(p_character_id);

    SELECT json_build_object(
        'success', true,
        'gold_spent', p_gold_cost,
        'points_refunded', v_points_to_return
    ) INTO v_result;

    RETURN v_result;
END;
$$;


ALTER FUNCTION rentearth.respec_attributes(p_user_id uuid, p_character_id uuid, p_gold_cost bigint) OWNER TO service_role;

--
-- Name: FUNCTION respec_attributes(p_user_id uuid, p_character_id uuid, p_gold_cost bigint); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.respec_attributes(p_user_id uuid, p_character_id uuid, p_gold_cost bigint) IS 'Full attribute respec with ownership validation. Resets all 8 attributes to 10, returns level + 20 points. Costs gold.';


--
-- Name: save_appearance(uuid, uuid, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint, smallint); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.save_appearance(p_user_id uuid, p_character_id uuid, p_skin_color smallint DEFAULT NULL::smallint, p_body_type smallint DEFAULT NULL::smallint, p_body_height smallint DEFAULT NULL::smallint, p_face_shape smallint DEFAULT NULL::smallint, p_eye_color smallint DEFAULT NULL::smallint, p_eye_shape smallint DEFAULT NULL::smallint, p_eyebrow_style smallint DEFAULT NULL::smallint, p_eyebrow_color smallint DEFAULT NULL::smallint, p_nose_style smallint DEFAULT NULL::smallint, p_mouth_style smallint DEFAULT NULL::smallint, p_hair_style smallint DEFAULT NULL::smallint, p_hair_color smallint DEFAULT NULL::smallint, p_facial_hair_style smallint DEFAULT NULL::smallint, p_facial_hair_color smallint DEFAULT NULL::smallint, p_scar_style smallint DEFAULT NULL::smallint, p_tattoo_style smallint DEFAULT NULL::smallint, p_tattoo_color smallint DEFAULT NULL::smallint, p_accessory_1 smallint DEFAULT NULL::smallint, p_accessory_2 smallint DEFAULT NULL::smallint, p_voice_type smallint DEFAULT NULL::smallint) RETURNS boolean
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
BEGIN
    -- Validate ownership: character must belong to the specified user
    IF NOT EXISTS (
        SELECT 1 FROM rentearth.character
        WHERE id = p_character_id AND user_id = p_user_id
    ) THEN
        RAISE EXCEPTION 'Character % does not belong to user %', p_character_id, p_user_id;
    END IF;

    UPDATE rentearth.character_appearance
    SET skin_color = COALESCE(p_skin_color, skin_color),
        body_type = COALESCE(p_body_type, body_type),
        body_height = COALESCE(p_body_height, body_height),
        face_shape = COALESCE(p_face_shape, face_shape),
        eye_color = COALESCE(p_eye_color, eye_color),
        eye_shape = COALESCE(p_eye_shape, eye_shape),
        eyebrow_style = COALESCE(p_eyebrow_style, eyebrow_style),
        eyebrow_color = COALESCE(p_eyebrow_color, eyebrow_color),
        nose_style = COALESCE(p_nose_style, nose_style),
        mouth_style = COALESCE(p_mouth_style, mouth_style),
        hair_style = COALESCE(p_hair_style, hair_style),
        hair_color = COALESCE(p_hair_color, hair_color),
        facial_hair_style = COALESCE(p_facial_hair_style, facial_hair_style),
        facial_hair_color = COALESCE(p_facial_hair_color, facial_hair_color),
        scar_style = COALESCE(p_scar_style, scar_style),
        tattoo_style = COALESCE(p_tattoo_style, tattoo_style),
        tattoo_color = COALESCE(p_tattoo_color, tattoo_color),
        accessory_1 = COALESCE(p_accessory_1, accessory_1),
        accessory_2 = COALESCE(p_accessory_2, accessory_2),
        voice_type = COALESCE(p_voice_type, voice_type),
        updated_at = timezone('utc', now())
    WHERE character_id = p_character_id;

    RETURN FOUND;
END;
$$;


ALTER FUNCTION rentearth.save_appearance(p_user_id uuid, p_character_id uuid, p_skin_color smallint, p_body_type smallint, p_body_height smallint, p_face_shape smallint, p_eye_color smallint, p_eye_shape smallint, p_eyebrow_style smallint, p_eyebrow_color smallint, p_nose_style smallint, p_mouth_style smallint, p_hair_style smallint, p_hair_color smallint, p_facial_hair_style smallint, p_facial_hair_color smallint, p_scar_style smallint, p_tattoo_style smallint, p_tattoo_color smallint, p_accessory_1 smallint, p_accessory_2 smallint, p_voice_type smallint) OWNER TO service_role;

--
-- Name: FUNCTION save_appearance(p_user_id uuid, p_character_id uuid, p_skin_color smallint, p_body_type smallint, p_body_height smallint, p_face_shape smallint, p_eye_color smallint, p_eye_shape smallint, p_eyebrow_style smallint, p_eyebrow_color smallint, p_nose_style smallint, p_mouth_style smallint, p_hair_style smallint, p_hair_color smallint, p_facial_hair_style smallint, p_facial_hair_color smallint, p_scar_style smallint, p_tattoo_style smallint, p_tattoo_color smallint, p_accessory_1 smallint, p_accessory_2 smallint, p_voice_type smallint); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.save_appearance(p_user_id uuid, p_character_id uuid, p_skin_color smallint, p_body_type smallint, p_body_height smallint, p_face_shape smallint, p_eye_color smallint, p_eye_shape smallint, p_eyebrow_style smallint, p_eyebrow_color smallint, p_nose_style smallint, p_mouth_style smallint, p_hair_style smallint, p_hair_color smallint, p_facial_hair_style smallint, p_facial_hair_color smallint, p_scar_style smallint, p_tattoo_style smallint, p_tattoo_color smallint, p_accessory_1 smallint, p_accessory_2 smallint, p_voice_type smallint) IS 'Update character appearance with ownership validation. Called by Axum with service_role.';


--
-- Name: save_character_state(uuid, uuid, text, real, real, real, real, real, real, real, integer, integer, integer, text, integer, bigint, interval, bigint, bigint); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.save_character_state(p_user_id uuid, p_character_id uuid, p_state_proto text DEFAULT NULL::text, p_world_x real DEFAULT NULL::real, p_world_y real DEFAULT NULL::real, p_world_z real DEFAULT NULL::real, p_rotation_yaw real DEFAULT NULL::real, p_last_safe_x real DEFAULT NULL::real, p_last_safe_y real DEFAULT NULL::real, p_last_safe_z real DEFAULT NULL::real, p_health_current integer DEFAULT NULL::integer, p_mana_current integer DEFAULT NULL::integer, p_stamina_current integer DEFAULT NULL::integer, p_current_zone text DEFAULT NULL::text, p_level integer DEFAULT NULL::integer, p_experience bigint DEFAULT NULL::bigint, p_playtime_delta interval DEFAULT NULL::interval, p_behavior_flags bigint DEFAULT NULL::bigint, p_emotional_flags bigint DEFAULT NULL::bigint) RETURNS boolean
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_state_bytes bytea;
BEGIN
    -- Validate ownership: character must belong to the specified user
    IF NOT EXISTS (
        SELECT 1 FROM rentearth.character
        WHERE id = p_character_id AND user_id = p_user_id
    ) THEN
        RAISE EXCEPTION 'Character % does not belong to user %', p_character_id, p_user_id;
    END IF;

    IF p_state_proto IS NOT NULL AND p_state_proto != '' THEN
        v_state_bytes := decode(p_state_proto, 'base64');
    END IF;

    IF v_state_bytes IS NOT NULL THEN
        INSERT INTO rentearth.character_state (character_id, state_proto, session_revision)
        VALUES (p_character_id, v_state_bytes, 1)
        ON CONFLICT (character_id) DO UPDATE
        SET state_proto = v_state_bytes,
            session_revision = rentearth.character_state.session_revision + 1,
            updated_at = timezone('utc', now());
    END IF;

    INSERT INTO rentearth.character_stats (
        character_id, world_x, world_y, world_z, rotation_yaw,
        last_safe_x, last_safe_y, last_safe_z,
        health_current, mana_current, stamina_current, current_zone, total_playtime
    )
    VALUES (
        p_character_id,
        COALESCE(p_world_x, 0), COALESCE(p_world_y, 0), COALESCE(p_world_z, 0), COALESCE(p_rotation_yaw, 0),
        COALESCE(p_last_safe_x, 0), COALESCE(p_last_safe_y, 0), COALESCE(p_last_safe_z, 0),
        COALESCE(p_health_current, 100), COALESCE(p_mana_current, 100), COALESCE(p_stamina_current, 100),
        COALESCE(p_current_zone, 'starting_area'), COALESCE(p_playtime_delta, '0 seconds')
    )
    ON CONFLICT (character_id) DO UPDATE
    SET world_x = COALESCE(p_world_x, rentearth.character_stats.world_x),
        world_y = COALESCE(p_world_y, rentearth.character_stats.world_y),
        world_z = COALESCE(p_world_z, rentearth.character_stats.world_z),
        rotation_yaw = COALESCE(p_rotation_yaw, rentearth.character_stats.rotation_yaw),
        last_safe_x = COALESCE(p_last_safe_x, rentearth.character_stats.last_safe_x),
        last_safe_y = COALESCE(p_last_safe_y, rentearth.character_stats.last_safe_y),
        last_safe_z = COALESCE(p_last_safe_z, rentearth.character_stats.last_safe_z),
        health_current = COALESCE(p_health_current, rentearth.character_stats.health_current),
        mana_current = COALESCE(p_mana_current, rentearth.character_stats.mana_current),
        stamina_current = COALESCE(p_stamina_current, rentearth.character_stats.stamina_current),
        current_zone = COALESCE(p_current_zone, rentearth.character_stats.current_zone),
        total_playtime = rentearth.character_stats.total_playtime + COALESCE(p_playtime_delta, '0 seconds'),
        updated_at = timezone('utc', now());

    IF p_level IS NOT NULL OR p_experience IS NOT NULL OR p_behavior_flags IS NOT NULL OR p_emotional_flags IS NOT NULL THEN
        UPDATE rentearth.character
        SET level = COALESCE(p_level, level),
            experience = COALESCE(p_experience, experience),
            behavior_flags = COALESCE(p_behavior_flags, behavior_flags),
            emotional_flags = COALESCE(p_emotional_flags, emotional_flags),
            updated_at = timezone('utc', now())
        WHERE id = p_character_id;
    END IF;

    RETURN true;
END;
$$;


ALTER FUNCTION rentearth.save_character_state(p_user_id uuid, p_character_id uuid, p_state_proto text, p_world_x real, p_world_y real, p_world_z real, p_rotation_yaw real, p_last_safe_x real, p_last_safe_y real, p_last_safe_z real, p_health_current integer, p_mana_current integer, p_stamina_current integer, p_current_zone text, p_level integer, p_experience bigint, p_playtime_delta interval, p_behavior_flags bigint, p_emotional_flags bigint) OWNER TO service_role;

--
-- Name: FUNCTION save_character_state(p_user_id uuid, p_character_id uuid, p_state_proto text, p_world_x real, p_world_y real, p_world_z real, p_rotation_yaw real, p_last_safe_x real, p_last_safe_y real, p_last_safe_z real, p_health_current integer, p_mana_current integer, p_stamina_current integer, p_current_zone text, p_level integer, p_experience bigint, p_playtime_delta interval, p_behavior_flags bigint, p_emotional_flags bigint); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.save_character_state(p_user_id uuid, p_character_id uuid, p_state_proto text, p_world_x real, p_world_y real, p_world_z real, p_rotation_yaw real, p_last_safe_x real, p_last_safe_y real, p_last_safe_z real, p_health_current integer, p_mana_current integer, p_stamina_current integer, p_current_zone text, p_level integer, p_experience bigint, p_playtime_delta interval, p_behavior_flags bigint, p_emotional_flags bigint) IS 'Save character state with ownership validation. Called by Axum with service_role.';


--
-- Name: save_chunk_modification(uuid, integer, integer, bytea, uuid); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.save_chunk_modification(p_world_id uuid, p_chunk_x integer, p_chunk_z integer, p_mod_data bytea, p_user_id uuid DEFAULT NULL::uuid) RETURNS boolean
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
BEGIN
    IF p_world_id IS NULL OR p_mod_data IS NULL THEN
        RETURN false;
    END IF;

    INSERT INTO rentearth.chunk_modifications (world_id, chunk_x, chunk_z, mod_data, modified_by, modified_at)
    VALUES (p_world_id, p_chunk_x, p_chunk_z, p_mod_data, p_user_id, timezone('utc', now()))
    ON CONFLICT (world_id, chunk_x, chunk_z)
    DO UPDATE SET
        mod_data = EXCLUDED.mod_data,
        modified_by = EXCLUDED.modified_by,
        modified_at = timezone('utc', now());

    RETURN true;
END;
$$;


ALTER FUNCTION rentearth.save_chunk_modification(p_world_id uuid, p_chunk_x integer, p_chunk_z integer, p_mod_data bytea, p_user_id uuid) OWNER TO service_role;

--
-- Name: FUNCTION save_chunk_modification(p_world_id uuid, p_chunk_x integer, p_chunk_z integer, p_mod_data bytea, p_user_id uuid); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.save_chunk_modification(p_world_id uuid, p_chunk_x integer, p_chunk_z integer, p_mod_data bytea, p_user_id uuid) IS 'Save or update terrain modification for a chunk. Upserts if chunk already has modifications.';


--
-- Name: save_inventory(uuid, uuid, text, bigint); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.save_inventory(p_user_id uuid, p_character_id uuid, p_items_proto text, p_gold bigint DEFAULT NULL::bigint) RETURNS boolean
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO ''
    AS $$
DECLARE
    v_items_bytes bytea;
BEGIN
    -- Validate ownership: character must belong to the specified user
    IF NOT EXISTS (
        SELECT 1 FROM rentearth.character
        WHERE id = p_character_id AND user_id = p_user_id
    ) THEN
        RAISE EXCEPTION 'Character % does not belong to user %', p_character_id, p_user_id;
    END IF;

    IF p_items_proto IS NOT NULL AND p_items_proto != '' THEN
        v_items_bytes := decode(p_items_proto, 'base64');
    ELSE
        v_items_bytes := '\x'::bytea;
    END IF;

    INSERT INTO rentearth.inventory (character_id, items_proto, gold, last_revision)
    VALUES (p_character_id, v_items_bytes, COALESCE(p_gold, 0), 1)
    ON CONFLICT (character_id) DO UPDATE
    SET items_proto = v_items_bytes,
        gold = COALESCE(p_gold, rentearth.inventory.gold),
        last_revision = rentearth.inventory.last_revision + 1,
        updated_at = timezone('utc', now());

    RETURN true;
END;
$$;


ALTER FUNCTION rentearth.save_inventory(p_user_id uuid, p_character_id uuid, p_items_proto text, p_gold bigint) OWNER TO service_role;

--
-- Name: FUNCTION save_inventory(p_user_id uuid, p_character_id uuid, p_items_proto text, p_gold bigint); Type: COMMENT; Schema: rentearth; Owner: service_role
--

COMMENT ON FUNCTION rentearth.save_inventory(p_user_id uuid, p_character_id uuid, p_items_proto text, p_gold bigint) IS 'Save character inventory with ownership validation. Called by Axum with service_role.';


--
-- Name: trg_touch_updated_at(); Type: FUNCTION; Schema: rentearth; Owner: service_role
--

CREATE FUNCTION rentearth.trg_touch_updated_at() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO ''
    AS $$
BEGIN
    NEW.updated_at := timezone('utc', now());
    RETURN NEW;
END;
$$;


ALTER FUNCTION rentearth.trg_touch_updated_at() OWNER TO service_role;

SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: archetype_states; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.archetype_states (
    archetype_id uuid NOT NULL,
    base_stats bytea DEFAULT '\x'::bytea NOT NULL,
    stat_growth bytea DEFAULT '\x'::bytea NOT NULL,
    prefab_local text DEFAULT ''::text NOT NULL,
    prefab_network text DEFAULT ''::text NOT NULL,
    icon_reference text DEFAULT ''::text NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL
);


ALTER TABLE rentearth.archetype_states OWNER TO supabase_admin;

--
-- Name: TABLE archetype_states; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.archetype_states IS 'Archetype ECS data (COLD table). Stats and Unity asset references for runtime.';


--
-- Name: archetypes; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.archetypes (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    slug text NOT NULL,
    description text DEFAULT ''::text NOT NULL,
    archetype_flags bigint DEFAULT 0 NOT NULL,
    unlock_flags bigint DEFAULT 0 NOT NULL,
    companion_slugs text[] DEFAULT '{}'::text[] NOT NULL,
    sort_order smallint DEFAULT 0 NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    CONSTRAINT archetypes_slug_length_chk CHECK (((char_length(slug) >= 1) AND (char_length(slug) <= 32))),
    CONSTRAINT archetypes_slug_trim_chk CHECK (((slug = btrim(slug)) AND (slug ~ '^[a-z][a-z0-9_]*$'::text)))
);


ALTER TABLE rentearth.archetypes OWNER TO supabase_admin;

--
-- Name: TABLE archetypes; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.archetypes IS 'Character class definitions (HOT table). Queryable metadata for filtering and UI.';


--
-- Name: character; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth."character" (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id uuid NOT NULL,
    slot smallint NOT NULL,
    first_name text NOT NULL,
    visual_type integer DEFAULT 0 NOT NULL,
    behavior_flags bigint DEFAULT 2 NOT NULL,
    emotional_flags bigint DEFAULT 1 NOT NULL,
    archetype_flags bigint DEFAULT 0 NOT NULL,
    level integer DEFAULT 1 NOT NULL,
    experience bigint DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    CONSTRAINT character_experience_check CHECK ((experience >= 0)),
    CONSTRAINT character_first_name_length_chk CHECK (((char_length(first_name) >= 1) AND (char_length(first_name) <= 32))),
    CONSTRAINT character_first_name_trim_chk CHECK ((first_name = btrim(first_name))),
    CONSTRAINT character_level_check CHECK ((level >= 1)),
    CONSTRAINT character_slot_check CHECK (((slot >= 0) AND (slot <= 9)))
);


ALTER TABLE rentearth."character" OWNER TO supabase_admin;

--
-- Name: TABLE "character"; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth."character" IS 'Per-player characters. Display name: "first_name of Haus username". user_id references Supabase auth.users.';


--
-- Name: COLUMN "character".slot; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth."character".slot IS 'Logical slot index per user (0-9).';


--
-- Name: COLUMN "character".first_name; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth."character".first_name IS 'Character first name (e.g., "Delta"). Display as "Delta of Haus {username}". Max 32 chars.';


--
-- Name: COLUMN "character".visual_type; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth."character".visual_type IS 'VisualType enum: 0=HUMAN_MALE, 1=HUMAN_FEMALE, 2=SKELETON_WARRIOR, etc.';


--
-- Name: COLUMN "character".behavior_flags; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth."character".behavior_flags IS 'BehaviorFlags bitfield: HOSTILE=1, FRIENDLY=2, PASSIVE=4, etc.';


--
-- Name: COLUMN "character".emotional_flags; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth."character".emotional_flags IS 'EmotionalFlags bitfield: NEUTRAL=1, HAPPY=2, ANGRY=4, etc.';


--
-- Name: COLUMN "character".archetype_flags; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth."character".archetype_flags IS 'ArchetypeFlags bitfield: WARRIOR=1, MAGE=2, ROGUE=4, MERCHANT=8, etc.';


--
-- Name: character_appearance; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.character_appearance (
    character_id uuid NOT NULL,
    skin_color smallint DEFAULT 0 NOT NULL,
    body_type smallint DEFAULT 0 NOT NULL,
    body_height smallint DEFAULT 50 NOT NULL,
    face_shape smallint DEFAULT 0 NOT NULL,
    eye_color smallint DEFAULT 0 NOT NULL,
    eye_shape smallint DEFAULT 0 NOT NULL,
    eyebrow_style smallint DEFAULT 0 NOT NULL,
    eyebrow_color smallint DEFAULT 0 NOT NULL,
    nose_style smallint DEFAULT 0 NOT NULL,
    mouth_style smallint DEFAULT 0 NOT NULL,
    hair_style smallint DEFAULT 0 NOT NULL,
    hair_color smallint DEFAULT 0 NOT NULL,
    facial_hair_style smallint DEFAULT 0 NOT NULL,
    facial_hair_color smallint DEFAULT 0 NOT NULL,
    scar_style smallint DEFAULT 0 NOT NULL,
    tattoo_style smallint DEFAULT 0 NOT NULL,
    tattoo_color smallint DEFAULT 0 NOT NULL,
    accessory_1 smallint DEFAULT 0 NOT NULL,
    accessory_2 smallint DEFAULT 0 NOT NULL,
    voice_type smallint DEFAULT 0 NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    CONSTRAINT character_appearance_body_height_check CHECK (((body_height >= 0) AND (body_height <= 100))),
    CONSTRAINT character_appearance_body_type_check CHECK (((body_type >= 0) AND (body_type <= 4))),
    CONSTRAINT character_appearance_eye_color_check CHECK (((eye_color >= 0) AND (eye_color <= 15))),
    CONSTRAINT character_appearance_eye_shape_check CHECK (((eye_shape >= 0) AND (eye_shape <= 7))),
    CONSTRAINT character_appearance_eyebrow_color_check CHECK (((eyebrow_color >= 0) AND (eyebrow_color <= 15))),
    CONSTRAINT character_appearance_eyebrow_style_check CHECK (((eyebrow_style >= 0) AND (eyebrow_style <= 7))),
    CONSTRAINT character_appearance_face_shape_check CHECK (((face_shape >= 0) AND (face_shape <= 7))),
    CONSTRAINT character_appearance_facial_hair_color_check CHECK (((facial_hair_color >= 0) AND (facial_hair_color <= 15))),
    CONSTRAINT character_appearance_facial_hair_style_check CHECK (((facial_hair_style >= 0) AND (facial_hair_style <= 15))),
    CONSTRAINT character_appearance_hair_color_check CHECK (((hair_color >= 0) AND (hair_color <= 15))),
    CONSTRAINT character_appearance_hair_style_check CHECK (((hair_style >= 0) AND (hair_style <= 31))),
    CONSTRAINT character_appearance_mouth_style_check CHECK (((mouth_style >= 0) AND (mouth_style <= 7))),
    CONSTRAINT character_appearance_nose_style_check CHECK (((nose_style >= 0) AND (nose_style <= 7))),
    CONSTRAINT character_appearance_scar_style_check CHECK (((scar_style >= 0) AND (scar_style <= 7))),
    CONSTRAINT character_appearance_skin_color_check CHECK (((skin_color >= 0) AND (skin_color <= 15))),
    CONSTRAINT character_appearance_tattoo_color_check CHECK (((tattoo_color >= 0) AND (tattoo_color <= 15))),
    CONSTRAINT character_appearance_tattoo_style_check CHECK (((tattoo_style >= 0) AND (tattoo_style <= 15))),
    CONSTRAINT character_appearance_voice_type_check CHECK (((voice_type >= 0) AND (voice_type <= 7)))
);


ALTER TABLE rentearth.character_appearance OWNER TO supabase_admin;

--
-- Name: TABLE character_appearance; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.character_appearance IS 'Character customization data (1:1 with character). Maps to CharacterAppearance proto.';


--
-- Name: character_progress; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.character_progress (
    character_id uuid NOT NULL,
    story_flags bigint DEFAULT 0 NOT NULL,
    dialogue_flags bigint DEFAULT 0 NOT NULL,
    tutorial_flags bigint DEFAULT 0 NOT NULL,
    achievement_flags bigint DEFAULT 0 NOT NULL,
    rep_farmers smallint DEFAULT 0 NOT NULL,
    rep_merchants smallint DEFAULT 0 NOT NULL,
    rep_explorers smallint DEFAULT 0 NOT NULL,
    rep_craftsmen smallint DEFAULT 0 NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL
);


ALTER TABLE rentearth.character_progress OWNER TO supabase_admin;

--
-- Name: TABLE character_progress; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.character_progress IS 'HOT table: Queryable progression flags and reputation thresholds.';


--
-- Name: character_progress_state; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.character_progress_state (
    character_id uuid NOT NULL,
    dialogue_history bytea DEFAULT '\x'::bytea NOT NULL,
    reputation_data bytea DEFAULT '\x'::bytea NOT NULL,
    quest_state bytea DEFAULT '\x'::bytea NOT NULL,
    npc_storylines bytea DEFAULT '\x'::bytea NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL
);


ALTER TABLE rentearth.character_progress_state OWNER TO supabase_admin;

--
-- Name: TABLE character_progress_state; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.character_progress_state IS 'COLD table: Serialized protobuf blobs for detailed progression data.';


--
-- Name: character_state; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.character_state (
    character_id uuid NOT NULL,
    state_proto bytea DEFAULT '\x'::bytea NOT NULL,
    session_revision bigint DEFAULT 0 NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL
);


ALTER TABLE rentearth.character_state OWNER TO supabase_admin;

--
-- Name: TABLE character_state; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.character_state IS 'COLD table: Opaque runtime state serialized as protobuf (buffs, cooldowns, combat state).';


--
-- Name: COLUMN character_state.state_proto; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_state.state_proto IS 'Serialized CharacterState protobuf consumed by Unity/Rust during login.';


--
-- Name: character_stats; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.character_stats (
    character_id uuid NOT NULL,
    world_x real DEFAULT 0 NOT NULL,
    world_y real DEFAULT 0 NOT NULL,
    world_z real DEFAULT 0 NOT NULL,
    rotation_yaw real DEFAULT 0 NOT NULL,
    last_safe_x real DEFAULT 0 NOT NULL,
    last_safe_y real DEFAULT 0 NOT NULL,
    last_safe_z real DEFAULT 0 NOT NULL,
    strength smallint DEFAULT 10 NOT NULL,
    agility smallint DEFAULT 10 NOT NULL,
    constitution smallint DEFAULT 10 NOT NULL,
    intelligence smallint DEFAULT 10 NOT NULL,
    wisdom smallint DEFAULT 10 NOT NULL,
    charisma smallint DEFAULT 10 NOT NULL,
    luck smallint DEFAULT 10 NOT NULL,
    faith smallint DEFAULT 10 NOT NULL,
    unspent_skill_points smallint DEFAULT 21 NOT NULL,
    health_current integer DEFAULT 205 NOT NULL,
    health_max integer DEFAULT 205 NOT NULL,
    mana_current integer DEFAULT 153 NOT NULL,
    mana_max integer DEFAULT 153 NOT NULL,
    stamina_current integer DEFAULT 180 NOT NULL,
    stamina_max integer DEFAULT 180 NOT NULL,
    attack_power integer DEFAULT 30 NOT NULL,
    spell_power integer DEFAULT 40 NOT NULL,
    defense integer DEFAULT 20 NOT NULL,
    magic_resist integer DEFAULT 25 NOT NULL,
    speed real DEFAULT 5.5 NOT NULL,
    crit_chance real DEFAULT 8.5 NOT NULL,
    crit_damage real DEFAULT 160.0 NOT NULL,
    cooldown_reduction real DEFAULT 5.0 NOT NULL,
    dodge_chance real DEFAULT 4.5 NOT NULL,
    healing_power integer DEFAULT 35 NOT NULL,
    holy_damage integer DEFAULT 15 NOT NULL,
    buff_duration real DEFAULT 105.0 NOT NULL,
    debuff_resist real DEFAULT 10.0 NOT NULL,
    loot_bonus real DEFAULT 5.0 NOT NULL,
    rare_find real DEFAULT 3.0 NOT NULL,
    crafting_quality real DEFAULT 5.0 NOT NULL,
    combat_rating integer DEFAULT 10 NOT NULL,
    rested_xp bigint DEFAULT 0 NOT NULL,
    current_zone text DEFAULT 'starting_area'::text NOT NULL,
    last_login_at timestamp with time zone,
    total_playtime interval DEFAULT '00:00:00'::interval NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    CONSTRAINT character_stats_agility_check CHECK (((agility >= 8) AND (agility <= 100))),
    CONSTRAINT character_stats_charisma_check CHECK (((charisma >= 8) AND (charisma <= 100))),
    CONSTRAINT character_stats_constitution_check CHECK (((constitution >= 8) AND (constitution <= 100))),
    CONSTRAINT character_stats_faith_check CHECK (((faith >= 8) AND (faith <= 100))),
    CONSTRAINT character_stats_intelligence_check CHECK (((intelligence >= 8) AND (intelligence <= 100))),
    CONSTRAINT character_stats_luck_check CHECK (((luck >= 8) AND (luck <= 100))),
    CONSTRAINT character_stats_rested_xp_check CHECK ((rested_xp >= 0)),
    CONSTRAINT character_stats_strength_check CHECK (((strength >= 8) AND (strength <= 100))),
    CONSTRAINT character_stats_unspent_skill_points_check CHECK ((unspent_skill_points >= 0)),
    CONSTRAINT character_stats_wisdom_check CHECK (((wisdom >= 8) AND (wisdom <= 100)))
);


ALTER TABLE rentearth.character_stats OWNER TO supabase_admin;

--
-- Name: TABLE character_stats; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.character_stats IS 'HOT table: Core attributes, derived stats, and position. All queryable character data.';


--
-- Name: COLUMN character_stats.world_x; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.world_x IS 'World X position (authoritative from Axum).';


--
-- Name: COLUMN character_stats.world_y; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.world_y IS 'World Y position (height).';


--
-- Name: COLUMN character_stats.world_z; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.world_z IS 'World Z position.';


--
-- Name: COLUMN character_stats.last_safe_x; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.last_safe_x IS 'Last safe X position for respawn.';


--
-- Name: COLUMN character_stats.last_safe_y; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.last_safe_y IS 'Last safe Y position for respawn.';


--
-- Name: COLUMN character_stats.last_safe_z; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.last_safe_z IS 'Last safe Z position for respawn.';


--
-- Name: COLUMN character_stats.strength; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.strength IS 'STR: Physical power, melee damage, carrying capacity. Base 10, cap 100.';


--
-- Name: COLUMN character_stats.agility; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.agility IS 'AGI: Speed, evasion, ranged accuracy, attack speed. Base 10, cap 100.';


--
-- Name: COLUMN character_stats.constitution; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.constitution IS 'CON: Health pool, stamina, physical resistance. Base 10, cap 100.';


--
-- Name: COLUMN character_stats.intelligence; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.intelligence IS 'INT: Mana pool, spell damage, crafting efficiency. Base 10, cap 100.';


--
-- Name: COLUMN character_stats.wisdom; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.wisdom IS 'WIS: Mana regen, cooldown reduction, perception. Base 10, cap 100.';


--
-- Name: COLUMN character_stats.charisma; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.charisma IS 'CHA: Prices, NPC relations, party buffs, summon power. Base 10, cap 100.';


--
-- Name: COLUMN character_stats.luck; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.luck IS 'LCK: Drop rates, crit chance, rare spawns, crafting quality. Base 10, cap 100.';


--
-- Name: COLUMN character_stats.faith; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.faith IS 'FTH: Healing power, holy damage, buff duration, debuff resist. Base 10, cap 100.';


--
-- Name: COLUMN character_stats.unspent_skill_points; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.unspent_skill_points IS 'Available skill points. 20 bonus at creation + 1/level. Level 1 starts with 21.';


--
-- Name: COLUMN character_stats.combat_rating; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.combat_rating IS 'Aggregate power level for matchmaking and content gating.';


--
-- Name: COLUMN character_stats.rested_xp; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.rested_xp IS 'Accumulated rested XP pool. Provides 2x XP until depleted.';


--
-- Name: COLUMN character_stats.current_zone; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.character_stats.current_zone IS 'Current zone/area identifier.';


--
-- Name: chunk_modifications; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.chunk_modifications (
    chunk_x integer NOT NULL,
    chunk_z integer NOT NULL,
    world_id uuid NOT NULL,
    mod_data bytea NOT NULL,
    modified_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    modified_by uuid
);


ALTER TABLE rentearth.chunk_modifications OWNER TO supabase_admin;

--
-- Name: TABLE chunk_modifications; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.chunk_modifications IS 'Player modifications to terrain chunks. Sparse storage - only modified chunks have rows.';


--
-- Name: inventory; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.inventory (
    character_id uuid NOT NULL,
    items_proto bytea DEFAULT '\x'::bytea NOT NULL,
    gold bigint DEFAULT 0 NOT NULL,
    last_revision bigint DEFAULT 0 NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    CONSTRAINT inventory_gold_check CHECK ((gold >= 0))
);


ALTER TABLE rentearth.inventory OWNER TO supabase_admin;

--
-- Name: TABLE inventory; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.inventory IS 'Authoritative per-character inventory payload stored as protobuf.';


--
-- Name: COLUMN inventory.items_proto; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.inventory.items_proto IS 'Serialized Inventory protobuf payload (bag slots + equipment).';


--
-- Name: item_definitions; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.item_definitions (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    slug text NOT NULL,
    display_name text NOT NULL,
    description text DEFAULT ''::text NOT NULL,
    category smallint DEFAULT 0 NOT NULL,
    rarity smallint DEFAULT 0 NOT NULL,
    bind_type smallint DEFAULT 0 NOT NULL,
    max_stack integer DEFAULT 1 NOT NULL,
    is_tradeable boolean DEFAULT true NOT NULL,
    equipment_slot smallint,
    required_level smallint DEFAULT 1 NOT NULL,
    required_archetype_flags bigint DEFAULT 0 NOT NULL,
    base_attack integer DEFAULT 0 NOT NULL,
    base_defense integer DEFAULT 0 NOT NULL,
    base_health integer DEFAULT 0 NOT NULL,
    base_mana integer DEFAULT 0 NOT NULL,
    base_speed real DEFAULT 0 NOT NULL,
    base_durability integer,
    socket_count smallint DEFAULT 0 NOT NULL,
    cooldown_ms integer DEFAULT 0 NOT NULL,
    use_effect_id text,
    buy_price bigint DEFAULT 0 NOT NULL,
    sell_price bigint DEFAULT 0 NOT NULL,
    icon_path text DEFAULT ''::text NOT NULL,
    prefab_path text DEFAULT ''::text NOT NULL,
    mesh_path text DEFAULT ''::text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    CONSTRAINT item_definitions_max_stack_check CHECK ((max_stack >= 1)),
    CONSTRAINT item_definitions_socket_count_check CHECK (((socket_count >= 0) AND (socket_count <= 3))),
    CONSTRAINT item_slug_format_chk CHECK (((slug = btrim(slug)) AND (slug ~ '^[a-z][a-z0-9_]*$'::text))),
    CONSTRAINT item_slug_length_chk CHECK (((char_length(slug) >= 1) AND (char_length(slug) <= 64)))
);


ALTER TABLE rentearth.item_definitions OWNER TO supabase_admin;

--
-- Name: TABLE item_definitions; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.item_definitions IS 'Master item catalog. Referenced by item_slug in inventory items.';


--
-- Name: COLUMN item_definitions.category; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.item_definitions.category IS 'ItemCategory: 0=EQUIPMENT, 1=CONSUMABLE, 2=MATERIAL, 3=QUEST, 4=CURRENCY, 5=KEY, 6=TOOL, 7=GEM, 8=ENCHANT';


--
-- Name: COLUMN item_definitions.rarity; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.item_definitions.rarity IS 'ItemRarity: 0=COMMON, 1=UNCOMMON, 2=RARE, 3=EPIC, 4=LEGENDARY';


--
-- Name: COLUMN item_definitions.bind_type; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.item_definitions.bind_type IS 'BindType: 0=NONE, 1=ON_PICKUP, 2=ON_EQUIP, 3=SOULBOUND';


--
-- Name: COLUMN item_definitions.equipment_slot; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON COLUMN rentearth.item_definitions.equipment_slot IS 'EquipmentSlot: 0=HEAD, 1=CHEST, 2=HANDS, 3=LEGS, 4=FEET, 5=WEAPON, 6=OFFHAND, 7-8=RINGS, 9=NECKLACE, 10=BACK';


--
-- Name: world_config; Type: TABLE; Schema: rentearth; Owner: supabase_admin
--

CREATE TABLE rentearth.world_config (
    world_id uuid DEFAULT gen_random_uuid() NOT NULL,
    world_seed bigint NOT NULL,
    terrain_config bytea NOT NULL,
    chunk_size integer DEFAULT 128 NOT NULL,
    world_bounds integer[] DEFAULT '{-4,4,-4,4}'::integer[] NOT NULL,
    created_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    updated_at timestamp with time zone DEFAULT timezone('utc'::text, now()) NOT NULL,
    CONSTRAINT world_config_chunk_size_chk CHECK (((chunk_size > 0) AND (chunk_size <= 256))),
    CONSTRAINT world_config_world_bounds_length_chk CHECK ((array_length(world_bounds, 1) = 4))
);


ALTER TABLE rentearth.world_config OWNER TO supabase_admin;

--
-- Name: TABLE world_config; Type: COMMENT; Schema: rentearth; Owner: supabase_admin
--

COMMENT ON TABLE rentearth.world_config IS 'World terrain configuration. Stores FastNoise params for deterministic terrain generation.';


--
-- Name: archetype_states archetype_states_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.archetype_states
    ADD CONSTRAINT archetype_states_pkey PRIMARY KEY (archetype_id);


--
-- Name: archetypes archetypes_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.archetypes
    ADD CONSTRAINT archetypes_pkey PRIMARY KEY (id);


--
-- Name: archetypes archetypes_slug_key; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.archetypes
    ADD CONSTRAINT archetypes_slug_key UNIQUE (slug);


--
-- Name: character_appearance character_appearance_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_appearance
    ADD CONSTRAINT character_appearance_pkey PRIMARY KEY (character_id);


--
-- Name: character character_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth."character"
    ADD CONSTRAINT character_pkey PRIMARY KEY (id);


--
-- Name: character_progress character_progress_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_progress
    ADD CONSTRAINT character_progress_pkey PRIMARY KEY (character_id);


--
-- Name: character_progress_state character_progress_state_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_progress_state
    ADD CONSTRAINT character_progress_state_pkey PRIMARY KEY (character_id);


--
-- Name: character_state character_state_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_state
    ADD CONSTRAINT character_state_pkey PRIMARY KEY (character_id);


--
-- Name: character_stats character_stats_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_stats
    ADD CONSTRAINT character_stats_pkey PRIMARY KEY (character_id);


--
-- Name: chunk_modifications chunk_modifications_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.chunk_modifications
    ADD CONSTRAINT chunk_modifications_pkey PRIMARY KEY (world_id, chunk_x, chunk_z);


--
-- Name: inventory inventory_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.inventory
    ADD CONSTRAINT inventory_pkey PRIMARY KEY (character_id);


--
-- Name: item_definitions item_definitions_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.item_definitions
    ADD CONSTRAINT item_definitions_pkey PRIMARY KEY (id);


--
-- Name: item_definitions item_definitions_slug_key; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.item_definitions
    ADD CONSTRAINT item_definitions_slug_key UNIQUE (slug);


--
-- Name: world_config world_config_pkey; Type: CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.world_config
    ADD CONSTRAINT world_config_pkey PRIMARY KEY (world_id);


--
-- Name: chunk_modifications_modified_by_fkey_idx; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX chunk_modifications_modified_by_fkey_idx ON rentearth.chunk_modifications USING btree (modified_by);


--
-- Name: idx_item_definitions_category; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_item_definitions_category ON rentearth.item_definitions USING btree (category) WHERE (is_active = true);


--
-- Name: idx_item_definitions_equipment_slot; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_item_definitions_equipment_slot ON rentearth.item_definitions USING btree (equipment_slot) WHERE ((equipment_slot IS NOT NULL) AND (is_active = true));


--
-- Name: idx_item_definitions_slug; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_item_definitions_slug ON rentearth.item_definitions USING btree (slug);


--
-- Name: idx_rentearth_archetypes_active; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_archetypes_active ON rentearth.archetypes USING btree (is_active) WHERE (is_active = true);


--
-- Name: idx_rentearth_archetypes_slug; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_archetypes_slug ON rentearth.archetypes USING btree (slug);


--
-- Name: idx_rentearth_character_stats_combat_rating; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_character_stats_combat_rating ON rentearth.character_stats USING btree (combat_rating);


--
-- Name: idx_rentearth_character_stats_position; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_character_stats_position ON rentearth.character_stats USING btree (world_x, world_z);


--
-- Name: idx_rentearth_character_stats_zone; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_character_stats_zone ON rentearth.character_stats USING btree (current_zone);


--
-- Name: idx_rentearth_character_user_id; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_character_user_id ON rentearth."character" USING btree (user_id);


--
-- Name: idx_rentearth_character_user_slot; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE UNIQUE INDEX idx_rentearth_character_user_slot ON rentearth."character" USING btree (user_id, slot);


--
-- Name: idx_rentearth_character_visual_type; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_character_visual_type ON rentearth."character" USING btree (visual_type);


--
-- Name: idx_rentearth_chunk_mods_coords; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_chunk_mods_coords ON rentearth.chunk_modifications USING btree (chunk_x, chunk_z);


--
-- Name: idx_rentearth_chunk_mods_modified; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_chunk_mods_modified ON rentearth.chunk_modifications USING btree (modified_at DESC);


--
-- Name: idx_rentearth_world_config_seed; Type: INDEX; Schema: rentearth; Owner: supabase_admin
--

CREATE INDEX idx_rentearth_world_config_seed ON rentearth.world_config USING btree (world_seed);


--
-- Name: character trg_character_levelup; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_character_levelup AFTER UPDATE OF level ON rentearth."character" FOR EACH ROW WHEN ((new.level > old.level)) EXECUTE FUNCTION rentearth.grant_skill_points_on_levelup();


--
-- Name: archetype_states trg_rentearth_archetype_states_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_archetype_states_touch_updated_at BEFORE UPDATE ON rentearth.archetype_states FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: archetypes trg_rentearth_archetypes_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_archetypes_touch_updated_at BEFORE UPDATE ON rentearth.archetypes FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: character_appearance trg_rentearth_character_appearance_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_character_appearance_touch_updated_at BEFORE UPDATE ON rentearth.character_appearance FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: character_progress_state trg_rentearth_character_progress_state_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_character_progress_state_touch_updated_at BEFORE UPDATE ON rentearth.character_progress_state FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: character_progress trg_rentearth_character_progress_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_character_progress_touch_updated_at BEFORE UPDATE ON rentearth.character_progress FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: character_state trg_rentearth_character_state_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_character_state_touch_updated_at BEFORE UPDATE ON rentearth.character_state FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: character_stats trg_rentearth_character_stats_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_character_stats_touch_updated_at BEFORE UPDATE ON rentearth.character_stats FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: character trg_rentearth_character_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_character_touch_updated_at BEFORE UPDATE ON rentearth."character" FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: inventory trg_rentearth_inventory_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_inventory_touch_updated_at BEFORE UPDATE ON rentearth.inventory FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: item_definitions trg_rentearth_item_definitions_touch_updated_at; Type: TRIGGER; Schema: rentearth; Owner: supabase_admin
--

CREATE TRIGGER trg_rentearth_item_definitions_touch_updated_at BEFORE UPDATE ON rentearth.item_definitions FOR EACH ROW EXECUTE FUNCTION rentearth.trg_touch_updated_at();


--
-- Name: archetype_states archetype_states_archetype_id_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.archetype_states
    ADD CONSTRAINT archetype_states_archetype_id_fkey FOREIGN KEY (archetype_id) REFERENCES rentearth.archetypes(id) ON DELETE CASCADE;


--
-- Name: character_appearance character_appearance_character_id_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_appearance
    ADD CONSTRAINT character_appearance_character_id_fkey FOREIGN KEY (character_id) REFERENCES rentearth."character"(id) ON DELETE CASCADE;


--
-- Name: character_progress character_progress_character_id_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_progress
    ADD CONSTRAINT character_progress_character_id_fkey FOREIGN KEY (character_id) REFERENCES rentearth."character"(id) ON DELETE CASCADE;


--
-- Name: character_progress_state character_progress_state_character_id_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_progress_state
    ADD CONSTRAINT character_progress_state_character_id_fkey FOREIGN KEY (character_id) REFERENCES rentearth."character"(id) ON DELETE CASCADE;


--
-- Name: character_state character_state_character_id_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_state
    ADD CONSTRAINT character_state_character_id_fkey FOREIGN KEY (character_id) REFERENCES rentearth."character"(id) ON DELETE CASCADE;


--
-- Name: character_stats character_stats_character_id_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.character_stats
    ADD CONSTRAINT character_stats_character_id_fkey FOREIGN KEY (character_id) REFERENCES rentearth."character"(id) ON DELETE CASCADE;


--
-- Name: character character_user_id_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth."character"
    ADD CONSTRAINT character_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE;


--
-- Name: chunk_modifications chunk_modifications_modified_by_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.chunk_modifications
    ADD CONSTRAINT chunk_modifications_modified_by_fkey FOREIGN KEY (modified_by) REFERENCES auth.users(id) ON DELETE SET NULL;


--
-- Name: chunk_modifications chunk_modifications_world_id_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.chunk_modifications
    ADD CONSTRAINT chunk_modifications_world_id_fkey FOREIGN KEY (world_id) REFERENCES rentearth.world_config(world_id) ON DELETE CASCADE;


--
-- Name: inventory inventory_character_id_fkey; Type: FK CONSTRAINT; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE ONLY rentearth.inventory
    ADD CONSTRAINT inventory_character_id_fkey FOREIGN KEY (character_id) REFERENCES rentearth."character"(id) ON DELETE CASCADE;


--
-- Name: archetype_states; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.archetype_states ENABLE ROW LEVEL SECURITY;

--
-- Name: archetypes; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.archetypes ENABLE ROW LEVEL SECURITY;

--
-- Name: archetypes authenticated_read_archetypes; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY authenticated_read_archetypes ON rentearth.archetypes FOR SELECT TO authenticated USING ((is_active = true));


--
-- Name: chunk_modifications authenticated_read_chunk_mods; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY authenticated_read_chunk_mods ON rentearth.chunk_modifications FOR SELECT TO authenticated USING (true);


--
-- Name: item_definitions authenticated_read_items; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY authenticated_read_items ON rentearth.item_definitions FOR SELECT TO authenticated USING ((is_active = true));


--
-- Name: world_config authenticated_read_world_config; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY authenticated_read_world_config ON rentearth.world_config FOR SELECT TO authenticated USING (true);


--
-- Name: character; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth."character" ENABLE ROW LEVEL SECURITY;

--
-- Name: character_appearance; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.character_appearance ENABLE ROW LEVEL SECURITY;

--
-- Name: character_progress; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.character_progress ENABLE ROW LEVEL SECURITY;

--
-- Name: character_progress_state; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.character_progress_state ENABLE ROW LEVEL SECURITY;

--
-- Name: character_state; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.character_state ENABLE ROW LEVEL SECURITY;

--
-- Name: character_stats; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.character_stats ENABLE ROW LEVEL SECURITY;

--
-- Name: chunk_modifications; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.chunk_modifications ENABLE ROW LEVEL SECURITY;

--
-- Name: inventory; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.inventory ENABLE ROW LEVEL SECURITY;

--
-- Name: item_definitions; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.item_definitions ENABLE ROW LEVEL SECURITY;

--
-- Name: character_appearance players_view_character_appearance; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY players_view_character_appearance ON rentearth.character_appearance FOR SELECT TO authenticated USING ((EXISTS ( SELECT 1
   FROM rentearth."character" c
  WHERE ((c.id = character_appearance.character_id) AND (c.user_id = ( SELECT auth.uid() AS uid))))));


--
-- Name: character_progress players_view_character_progress; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY players_view_character_progress ON rentearth.character_progress FOR SELECT TO authenticated USING ((EXISTS ( SELECT 1
   FROM rentearth."character" c
  WHERE ((c.id = character_progress.character_id) AND (c.user_id = ( SELECT auth.uid() AS uid))))));


--
-- Name: character_state players_view_character_state; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY players_view_character_state ON rentearth.character_state FOR SELECT TO authenticated USING ((EXISTS ( SELECT 1
   FROM rentearth."character" c
  WHERE ((c.id = character_state.character_id) AND (c.user_id = ( SELECT auth.uid() AS uid))))));


--
-- Name: character players_view_characters; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY players_view_characters ON rentearth."character" FOR SELECT TO authenticated USING ((( SELECT auth.uid() AS uid) = user_id));


--
-- Name: inventory players_view_own_inventory; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY players_view_own_inventory ON rentearth.inventory FOR SELECT TO authenticated USING ((EXISTS ( SELECT 1
   FROM rentearth."character" c
  WHERE ((c.id = inventory.character_id) AND (c.user_id = ( SELECT auth.uid() AS uid))))));


--
-- Name: character_stats players_view_own_stats; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY players_view_own_stats ON rentearth.character_stats FOR SELECT TO authenticated USING ((EXISTS ( SELECT 1
   FROM rentearth."character" c
  WHERE ((c.id = character_stats.character_id) AND (c.user_id = ( SELECT auth.uid() AS uid))))));


--
-- Name: archetype_states service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.archetype_states TO service_role USING (true) WITH CHECK (true);


--
-- Name: archetypes service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.archetypes TO service_role USING (true) WITH CHECK (true);


--
-- Name: character service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth."character" TO service_role USING (true) WITH CHECK (true);


--
-- Name: character_appearance service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.character_appearance TO service_role USING (true) WITH CHECK (true);


--
-- Name: character_progress service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.character_progress TO service_role USING (true) WITH CHECK (true);


--
-- Name: character_progress_state service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.character_progress_state TO service_role USING (true) WITH CHECK (true);


--
-- Name: character_state service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.character_state TO service_role USING (true) WITH CHECK (true);


--
-- Name: character_stats service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.character_stats TO service_role USING (true) WITH CHECK (true);


--
-- Name: chunk_modifications service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.chunk_modifications TO service_role USING (true) WITH CHECK (true);


--
-- Name: inventory service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.inventory TO service_role USING (true) WITH CHECK (true);


--
-- Name: item_definitions service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.item_definitions TO service_role USING (true) WITH CHECK (true);


--
-- Name: world_config service_role_all; Type: POLICY; Schema: rentearth; Owner: supabase_admin
--

CREATE POLICY service_role_all ON rentearth.world_config TO service_role USING (true) WITH CHECK (true);


--
-- Name: world_config; Type: ROW SECURITY; Schema: rentearth; Owner: supabase_admin
--

ALTER TABLE rentearth.world_config ENABLE ROW LEVEL SECURITY;

--
-- Name: SCHEMA rentearth; Type: ACL; Schema: -; Owner: postgres
--

GRANT USAGE ON SCHEMA rentearth TO service_role;


--
-- Name: FUNCTION allocate_skill_point(p_user_id uuid, p_character_id uuid, p_attribute text); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.allocate_skill_point(p_user_id uuid, p_character_id uuid, p_attribute text) FROM PUBLIC;


--
-- Name: FUNCTION create_character(p_user_id uuid, p_slot integer, p_first_name text, p_username text, p_archetype_slug text, p_visual_type integer, p_spawn_x real, p_spawn_y real, p_spawn_z real); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.create_character(p_user_id uuid, p_slot integer, p_first_name text, p_username text, p_archetype_slug text, p_visual_type integer, p_spawn_x real, p_spawn_y real, p_spawn_z real) FROM PUBLIC;


--
-- Name: FUNCTION delete_character(p_user_id uuid, p_slot integer); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.delete_character(p_user_id uuid, p_slot integer) FROM PUBLIC;


--
-- Name: FUNCTION get_appearance(p_user_id uuid, p_character_id uuid); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.get_appearance(p_user_id uuid, p_character_id uuid) FROM PUBLIC;


--
-- Name: FUNCTION get_character_full_for_profile(p_user_id uuid, p_character_id uuid); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.get_character_full_for_profile(p_user_id uuid, p_character_id uuid) FROM PUBLIC;


--
-- Name: FUNCTION get_characters_for_profile(p_user_id uuid); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.get_characters_for_profile(p_user_id uuid) FROM PUBLIC;


--
-- Name: FUNCTION get_chunk_modifications(p_world_id uuid, p_chunk_coords integer[]); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.get_chunk_modifications(p_world_id uuid, p_chunk_coords integer[]) FROM PUBLIC;


--
-- Name: FUNCTION get_item(p_slug text); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.get_item(p_slug text) FROM PUBLIC;


--
-- Name: FUNCTION get_world_config(p_world_id uuid); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.get_world_config(p_world_id uuid) FROM PUBLIC;


--
-- Name: FUNCTION grant_skill_points_on_levelup(); Type: ACL; Schema: rentearth; Owner: supabase_admin
--

REVOKE ALL ON FUNCTION rentearth.grant_skill_points_on_levelup() FROM PUBLIC;
GRANT ALL ON FUNCTION rentearth.grant_skill_points_on_levelup() TO service_role;


--
-- Name: FUNCTION list_archetypes(); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.list_archetypes() FROM PUBLIC;


--
-- Name: FUNCTION list_characters(p_user_id uuid, p_username text); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.list_characters(p_user_id uuid, p_username text) FROM PUBLIC;


--
-- Name: FUNCTION list_items(p_category smallint, p_equipment_slot smallint); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.list_items(p_category smallint, p_equipment_slot smallint) FROM PUBLIC;


--
-- Name: FUNCTION load_character(p_user_id uuid, p_slot integer, p_username text); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.load_character(p_user_id uuid, p_slot integer, p_username text) FROM PUBLIC;


--
-- Name: FUNCTION load_party(p_user_id uuid, p_username text, p_primary_slot integer); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.load_party(p_user_id uuid, p_username text, p_primary_slot integer) FROM PUBLIC;


--
-- Name: FUNCTION recalculate_derived_stats(p_character_id uuid); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.recalculate_derived_stats(p_character_id uuid) FROM PUBLIC;


--
-- Name: FUNCTION respec_attributes(p_user_id uuid, p_character_id uuid, p_gold_cost bigint); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.respec_attributes(p_user_id uuid, p_character_id uuid, p_gold_cost bigint) FROM PUBLIC;


--
-- Name: FUNCTION save_appearance(p_user_id uuid, p_character_id uuid, p_skin_color smallint, p_body_type smallint, p_body_height smallint, p_face_shape smallint, p_eye_color smallint, p_eye_shape smallint, p_eyebrow_style smallint, p_eyebrow_color smallint, p_nose_style smallint, p_mouth_style smallint, p_hair_style smallint, p_hair_color smallint, p_facial_hair_style smallint, p_facial_hair_color smallint, p_scar_style smallint, p_tattoo_style smallint, p_tattoo_color smallint, p_accessory_1 smallint, p_accessory_2 smallint, p_voice_type smallint); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.save_appearance(p_user_id uuid, p_character_id uuid, p_skin_color smallint, p_body_type smallint, p_body_height smallint, p_face_shape smallint, p_eye_color smallint, p_eye_shape smallint, p_eyebrow_style smallint, p_eyebrow_color smallint, p_nose_style smallint, p_mouth_style smallint, p_hair_style smallint, p_hair_color smallint, p_facial_hair_style smallint, p_facial_hair_color smallint, p_scar_style smallint, p_tattoo_style smallint, p_tattoo_color smallint, p_accessory_1 smallint, p_accessory_2 smallint, p_voice_type smallint) FROM PUBLIC;


--
-- Name: FUNCTION save_character_state(p_user_id uuid, p_character_id uuid, p_state_proto text, p_world_x real, p_world_y real, p_world_z real, p_rotation_yaw real, p_last_safe_x real, p_last_safe_y real, p_last_safe_z real, p_health_current integer, p_mana_current integer, p_stamina_current integer, p_current_zone text, p_level integer, p_experience bigint, p_playtime_delta interval, p_behavior_flags bigint, p_emotional_flags bigint); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.save_character_state(p_user_id uuid, p_character_id uuid, p_state_proto text, p_world_x real, p_world_y real, p_world_z real, p_rotation_yaw real, p_last_safe_x real, p_last_safe_y real, p_last_safe_z real, p_health_current integer, p_mana_current integer, p_stamina_current integer, p_current_zone text, p_level integer, p_experience bigint, p_playtime_delta interval, p_behavior_flags bigint, p_emotional_flags bigint) FROM PUBLIC;


--
-- Name: FUNCTION save_chunk_modification(p_world_id uuid, p_chunk_x integer, p_chunk_z integer, p_mod_data bytea, p_user_id uuid); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.save_chunk_modification(p_world_id uuid, p_chunk_x integer, p_chunk_z integer, p_mod_data bytea, p_user_id uuid) FROM PUBLIC;


--
-- Name: FUNCTION save_inventory(p_user_id uuid, p_character_id uuid, p_items_proto text, p_gold bigint); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.save_inventory(p_user_id uuid, p_character_id uuid, p_items_proto text, p_gold bigint) FROM PUBLIC;


--
-- Name: FUNCTION trg_touch_updated_at(); Type: ACL; Schema: rentearth; Owner: service_role
--

REVOKE ALL ON FUNCTION rentearth.trg_touch_updated_at() FROM PUBLIC;


--
-- Name: TABLE archetype_states; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.archetype_states TO service_role;


--
-- Name: TABLE archetypes; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.archetypes TO service_role;


--
-- Name: TABLE "character"; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth."character" TO service_role;


--
-- Name: TABLE character_appearance; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.character_appearance TO service_role;


--
-- Name: TABLE character_progress; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.character_progress TO service_role;


--
-- Name: TABLE character_progress_state; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.character_progress_state TO service_role;


--
-- Name: TABLE character_state; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.character_state TO service_role;


--
-- Name: TABLE character_stats; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.character_stats TO service_role;


--
-- Name: TABLE chunk_modifications; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.chunk_modifications TO service_role;


--
-- Name: TABLE inventory; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.inventory TO service_role;


--
-- Name: TABLE item_definitions; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.item_definitions TO service_role;


--
-- Name: TABLE world_config; Type: ACL; Schema: rentearth; Owner: supabase_admin
--

GRANT ALL ON TABLE rentearth.world_config TO service_role;


--
-- Name: DEFAULT PRIVILEGES FOR SEQUENCES; Type: DEFAULT ACL; Schema: rentearth; Owner: supabase_admin
--

ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA rentearth GRANT ALL ON SEQUENCES TO service_role;


--
-- Name: DEFAULT PRIVILEGES FOR FUNCTIONS; Type: DEFAULT ACL; Schema: rentearth; Owner: supabase_admin
--

ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA rentearth GRANT ALL ON FUNCTIONS TO service_role;


--
-- Name: DEFAULT PRIVILEGES FOR TABLES; Type: DEFAULT ACL; Schema: rentearth; Owner: supabase_admin
--

ALTER DEFAULT PRIVILEGES FOR ROLE supabase_admin IN SCHEMA rentearth GRANT ALL ON TABLES TO service_role;


--
-- PostgreSQL database dump complete
--

\unrestrict pQSeCEIY8PZSZSBgf3yNAFhl22wxXRLb4SJYMhAsM1xdDRf36GYNAmiiXgqRaSg


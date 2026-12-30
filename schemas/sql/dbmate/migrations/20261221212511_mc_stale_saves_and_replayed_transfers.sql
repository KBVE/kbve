-- migrate:up

-- A save that arrives after a newer one no longer replaces it, and a batch of
-- transfers can be sent twice (#136 item 13).
CREATE OR REPLACE FUNCTION mc.service_save_player(p_snapshot JSONB) RETURNS TEXT LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE v_player_uuid TEXT; v_server_id TEXT; v_position JSONB;
BEGIN
    v_player_uuid := mc.normalize_mc_uuid(p_snapshot->>'player_uuid');
    v_server_id := p_snapshot->>'server_id';
    IF v_server_id IS NULL OR v_server_id = '' THEN RAISE EXCEPTION 'server_id is required in snapshot' USING ERRCODE = '22023'; END IF;
    v_position := p_snapshot->'position';
    -- captured_at is capped at now: one save stamped by a fast clock must not
    -- shut out the later ones.
    INSERT INTO mc.player (player_uuid, server_id, player_name, user_id, pos_x, pos_y, pos_z, pos_yaw, pos_pitch, world, game_mode, health, food_level, saturation, xp_level, xp_points, inventory, ender_chest, selected_slot, captured_at)
    VALUES (v_player_uuid, v_server_id, COALESCE(p_snapshot->>'player_name', ''), CASE WHEN p_snapshot->>'user_id' IS NOT NULL THEN (p_snapshot->>'user_id')::UUID ELSE NULL END, COALESCE((v_position->>'x')::DOUBLE PRECISION, 0), COALESCE((v_position->>'y')::DOUBLE PRECISION, 0), COALESCE((v_position->>'z')::DOUBLE PRECISION, 0), COALESCE((v_position->>'yaw')::REAL, 0), COALESCE((v_position->>'pitch')::REAL, 0), COALESCE(v_position->>'world', 'minecraft:overworld'), COALESCE((p_snapshot->>'game_mode')::INTEGER, 0), COALESCE((p_snapshot->>'health')::REAL, 20.0), COALESCE((p_snapshot->>'food_level')::INTEGER, 20), COALESCE((p_snapshot->>'saturation')::REAL, 5.0), COALESCE((p_snapshot->>'experience_level')::INTEGER, 0), COALESCE((p_snapshot->>'experience_points')::INTEGER, 0), COALESCE(p_snapshot->'inventory'->'slots', '[]'::JSONB), COALESCE(p_snapshot->'ender_chest', '[]'::JSONB), COALESCE((p_snapshot->'inventory'->>'selected_slot')::INTEGER, 0), LEAST((p_snapshot->>'captured_at')::TIMESTAMPTZ, NOW()))
    ON CONFLICT (player_uuid, server_id) DO UPDATE SET player_name = EXCLUDED.player_name, user_id = EXCLUDED.user_id, pos_x = EXCLUDED.pos_x, pos_y = EXCLUDED.pos_y, pos_z = EXCLUDED.pos_z, pos_yaw = EXCLUDED.pos_yaw, pos_pitch = EXCLUDED.pos_pitch, world = EXCLUDED.world, game_mode = EXCLUDED.game_mode, health = EXCLUDED.health, food_level = EXCLUDED.food_level, saturation = EXCLUDED.saturation, xp_level = EXCLUDED.xp_level, xp_points = EXCLUDED.xp_points, inventory = EXCLUDED.inventory, ender_chest = EXCLUDED.ender_chest, selected_slot = EXCLUDED.selected_slot, captured_at = EXCLUDED.captured_at
    WHERE EXCLUDED.captured_at >= mc.player.captured_at OR mc.player.captured_at > NOW();
    RETURN v_player_uuid;
END; $$;

CREATE OR REPLACE FUNCTION mc.service_save_container(p_container JSONB, p_server_id TEXT) RETURNS TEXT LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE v_container_id TEXT; v_position JSONB;
BEGIN
    v_container_id := p_container->>'container_id';
    IF v_container_id IS NULL OR v_container_id = '' THEN RAISE EXCEPTION 'container_id is required in container' USING ERRCODE = '22023'; END IF;
    IF p_server_id IS NULL OR p_server_id = '' THEN RAISE EXCEPTION 'server_id is required' USING ERRCODE = '22023'; END IF;
    v_position := p_container->'position';
    -- captured_at is capped at now: one save stamped by a fast clock must not
    -- shut out the later ones.
    INSERT INTO mc.container (container_id, server_id, container_type, world, pos_x, pos_y, pos_z, custom_name, slots, captured_at)
    VALUES (v_container_id, p_server_id, COALESCE((p_container->>'type')::INTEGER, 0), COALESCE(p_container->>'world', v_position->>'world'), (v_position->>'x')::INTEGER, (v_position->>'y')::INTEGER, (v_position->>'z')::INTEGER, p_container->>'custom_name', COALESCE(p_container->'slots', '[]'::JSONB), LEAST((p_container->>'captured_at')::TIMESTAMPTZ, NOW()))
    ON CONFLICT (container_id, server_id) DO UPDATE SET container_type = EXCLUDED.container_type, world = EXCLUDED.world, pos_x = EXCLUDED.pos_x, pos_y = EXCLUDED.pos_y, pos_z = EXCLUDED.pos_z, custom_name = EXCLUDED.custom_name, slots = EXCLUDED.slots, captured_at = EXCLUDED.captured_at
    WHERE EXCLUDED.captured_at >= mc.container.captured_at OR mc.container.captured_at > NOW();
    RETURN v_container_id;
END; $$;

CREATE OR REPLACE FUNCTION mc.service_record_transfers(p_batch JSONB) RETURNS INTEGER LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE v_count INTEGER;
BEGIN
    IF p_batch IS NULL OR jsonb_typeof(p_batch) <> 'array' THEN RAISE EXCEPTION 'p_batch must be a JSONB array' USING ERRCODE = '22023'; END IF;
    IF jsonb_array_length(p_batch) = 0 THEN RETURN 0; END IF;
    IF jsonb_array_length(p_batch) > 1000 THEN RAISE EXCEPTION 'Batch size exceeds limit of 1000 transfers' USING ERRCODE = '22023'; END IF;
    INSERT INTO mc.transfer (transfer_id, transfer_type, server_id, world, item, source_player_uuid, source_container_id, source_slot, dest_player_uuid, dest_container_id, dest_slot, transferred_at)
    SELECT t->>'transfer_id', COALESCE((t->>'type')::INTEGER, 0), t->>'server_id', t->>'world', COALESCE(t->'item', '{}'::JSONB), t->>'source_player_uuid', t->>'source_container_id', (t->>'source_slot')::INTEGER, t->>'dest_player_uuid', t->>'dest_container_id', (t->>'dest_slot')::INTEGER, COALESCE((t->>'timestamp')::TIMESTAMPTZ, NOW())
    FROM jsonb_array_elements(p_batch) AS t
    ON CONFLICT (transfer_id) DO NOTHING;
    GET DIAGNOSTICS v_count = ROW_COUNT;
    RETURN v_count;
END; $$;

COMMENT ON FUNCTION mc.service_save_player(JSONB) IS
    'Upserts a player snapshot. One captured before the stored snapshot is left out without an error.';
COMMENT ON FUNCTION mc.service_save_container(JSONB, TEXT) IS
    'Upserts a container''s slots. A state captured before the stored one is left out without an error.';
COMMENT ON FUNCTION mc.service_record_transfers(JSONB) IS
    'Records up to 1000 transfers and returns how many were new. A transfer_id already recorded is skipped, so a batch can be sent again.';

-- migrate:down

CREATE OR REPLACE FUNCTION mc.service_save_player(p_snapshot JSONB) RETURNS TEXT LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE v_player_uuid TEXT; v_server_id TEXT; v_position JSONB;
BEGIN
    v_player_uuid := mc.normalize_mc_uuid(p_snapshot->>'player_uuid');
    v_server_id := p_snapshot->>'server_id';
    IF v_server_id IS NULL OR v_server_id = '' THEN RAISE EXCEPTION 'server_id is required in snapshot' USING ERRCODE = '22023'; END IF;
    v_position := p_snapshot->'position';
    INSERT INTO mc.player (player_uuid, server_id, player_name, user_id, pos_x, pos_y, pos_z, pos_yaw, pos_pitch, world, game_mode, health, food_level, saturation, xp_level, xp_points, inventory, ender_chest, selected_slot, captured_at)
    VALUES (v_player_uuid, v_server_id, COALESCE(p_snapshot->>'player_name', ''), CASE WHEN p_snapshot->>'user_id' IS NOT NULL THEN (p_snapshot->>'user_id')::UUID ELSE NULL END, COALESCE((v_position->>'x')::DOUBLE PRECISION, 0), COALESCE((v_position->>'y')::DOUBLE PRECISION, 0), COALESCE((v_position->>'z')::DOUBLE PRECISION, 0), COALESCE((v_position->>'yaw')::REAL, 0), COALESCE((v_position->>'pitch')::REAL, 0), COALESCE(v_position->>'world', 'minecraft:overworld'), COALESCE((p_snapshot->>'game_mode')::INTEGER, 0), COALESCE((p_snapshot->>'health')::REAL, 20.0), COALESCE((p_snapshot->>'food_level')::INTEGER, 20), COALESCE((p_snapshot->>'saturation')::REAL, 5.0), COALESCE((p_snapshot->>'experience_level')::INTEGER, 0), COALESCE((p_snapshot->>'experience_points')::INTEGER, 0), COALESCE(p_snapshot->'inventory'->'slots', '[]'::JSONB), COALESCE(p_snapshot->'ender_chest', '[]'::JSONB), COALESCE((p_snapshot->'inventory'->>'selected_slot')::INTEGER, 0), COALESCE((p_snapshot->>'captured_at')::TIMESTAMPTZ, NOW()))
    ON CONFLICT (player_uuid, server_id) DO UPDATE SET player_name = EXCLUDED.player_name, user_id = EXCLUDED.user_id, pos_x = EXCLUDED.pos_x, pos_y = EXCLUDED.pos_y, pos_z = EXCLUDED.pos_z, pos_yaw = EXCLUDED.pos_yaw, pos_pitch = EXCLUDED.pos_pitch, world = EXCLUDED.world, game_mode = EXCLUDED.game_mode, health = EXCLUDED.health, food_level = EXCLUDED.food_level, saturation = EXCLUDED.saturation, xp_level = EXCLUDED.xp_level, xp_points = EXCLUDED.xp_points, inventory = EXCLUDED.inventory, ender_chest = EXCLUDED.ender_chest, selected_slot = EXCLUDED.selected_slot, captured_at = EXCLUDED.captured_at;
    RETURN v_player_uuid;
END; $$;

CREATE OR REPLACE FUNCTION mc.service_save_container(p_container JSONB, p_server_id TEXT) RETURNS TEXT LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE v_container_id TEXT; v_position JSONB;
BEGIN
    v_container_id := p_container->>'container_id';
    IF v_container_id IS NULL OR v_container_id = '' THEN RAISE EXCEPTION 'container_id is required in container' USING ERRCODE = '22023'; END IF;
    IF p_server_id IS NULL OR p_server_id = '' THEN RAISE EXCEPTION 'server_id is required' USING ERRCODE = '22023'; END IF;
    v_position := p_container->'position';
    INSERT INTO mc.container (container_id, server_id, container_type, world, pos_x, pos_y, pos_z, custom_name, slots, captured_at)
    VALUES (v_container_id, p_server_id, COALESCE((p_container->>'type')::INTEGER, 0), COALESCE(p_container->>'world', v_position->>'world'), (v_position->>'x')::INTEGER, (v_position->>'y')::INTEGER, (v_position->>'z')::INTEGER, p_container->>'custom_name', COALESCE(p_container->'slots', '[]'::JSONB), COALESCE((p_container->>'captured_at')::TIMESTAMPTZ, NOW()))
    ON CONFLICT (container_id, server_id) DO UPDATE SET container_type = EXCLUDED.container_type, world = EXCLUDED.world, pos_x = EXCLUDED.pos_x, pos_y = EXCLUDED.pos_y, pos_z = EXCLUDED.pos_z, custom_name = EXCLUDED.custom_name, slots = EXCLUDED.slots, captured_at = EXCLUDED.captured_at;
    RETURN v_container_id;
END; $$;

CREATE OR REPLACE FUNCTION mc.service_record_transfers(p_batch JSONB) RETURNS INTEGER LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE v_count INTEGER;
BEGIN
    IF p_batch IS NULL OR jsonb_typeof(p_batch) <> 'array' THEN RAISE EXCEPTION 'p_batch must be a JSONB array' USING ERRCODE = '22023'; END IF;
    IF jsonb_array_length(p_batch) = 0 THEN RETURN 0; END IF;
    IF jsonb_array_length(p_batch) > 1000 THEN RAISE EXCEPTION 'Batch size exceeds limit of 1000 transfers' USING ERRCODE = '22023'; END IF;
    INSERT INTO mc.transfer (transfer_id, transfer_type, server_id, world, item, source_player_uuid, source_container_id, source_slot, dest_player_uuid, dest_container_id, dest_slot, transferred_at)
    SELECT t->>'transfer_id', COALESCE((t->>'type')::INTEGER, 0), t->>'server_id', t->>'world', COALESCE(t->'item', '{}'::JSONB), t->>'source_player_uuid', t->>'source_container_id', (t->>'source_slot')::INTEGER, t->>'dest_player_uuid', t->>'dest_container_id', (t->>'dest_slot')::INTEGER, COALESCE((t->>'timestamp')::TIMESTAMPTZ, NOW())
    FROM jsonb_array_elements(p_batch) AS t;
    GET DIAGNOSTICS v_count = ROW_COUNT;
    RETURN v_count;
END; $$;

COMMENT ON FUNCTION mc.service_save_player(JSONB) IS NULL;
COMMENT ON FUNCTION mc.service_save_container(JSONB, TEXT) IS NULL;
COMMENT ON FUNCTION mc.service_record_transfers(JSONB) IS NULL;

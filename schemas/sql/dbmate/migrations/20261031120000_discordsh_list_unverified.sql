-- migrate:up

-- ============================================================
-- DISCORDSH — a server is listed as soon as it is submitted.
--
-- Verifying was the price of being seen, and an owner who would rather
-- not add a new bot to their server paid it by not being listed at all.
-- A server now goes live on submit; verifying earns the Verified badge
-- and takes the listing over from anyone who claimed it first, which
-- service_verify_server already does. The invite must still lead to the
-- guild, which kbve-ballot checks before this is called.
--
-- What kept a claimant to five unreviewed listings now keeps them to
-- five unverified ones. Bots are unchanged: staff still review them.
--
-- Source of truth: schemas/sql/schema/discordsh/discordsh_servers.sql
-- Depends on: 20261030130000
-- ============================================================

CREATE OR REPLACE FUNCTION discordsh.service_submit_server(
    p_owner_id    UUID,
    p_server_id   TEXT,
    p_name        TEXT,
    p_summary     TEXT,
    p_invite_code TEXT,
    p_description TEXT DEFAULT NULL,
    p_icon_url    TEXT DEFAULT NULL,
    p_banner_url  TEXT DEFAULT NULL,
    p_categories  SMALLINT[] DEFAULT '{}',
    p_tags        TEXT[] DEFAULT '{}',
    p_slug        TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_unverified INTEGER;
BEGIN
    IF p_server_id IS NULL OR p_server_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid server ID format.'::TEXT;
        RETURN;
    END IF;

    IF p_invite_code IS NULL OR p_invite_code !~ '^[a-zA-Z0-9_-]{2,32}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid invite code format.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtext('submit:' || p_owner_id::text));

    SELECT count(*) INTO v_unverified
      FROM discordsh.listings l
     WHERE l.owner_id = p_owner_id
       AND l.verified_at IS NULL
       AND l.status IN (1, 2);

    IF v_unverified >= 5 THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'You have 5 unverified listings. Verify one before listing another.'::TEXT;
        RETURN;
    END IF;

    IF EXISTS (SELECT 1 FROM discordsh.listings l WHERE l.listing_id = p_server_id) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server already listed.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.listings (
        listing_id, kind, owner_id, slug, name, summary,
        description, icon_url, banner_url, categories, tags, status
    )
    VALUES (
        p_server_id, 'server', p_owner_id, p_slug, p_name, p_summary,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags, 1
    );

    INSERT INTO discordsh.servers (server_id, invite_code)
    VALUES (p_server_id, p_invite_code);

    RETURN QUERY SELECT true, p_server_id, 'Server listed.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Server ID, slug or invite code already in use.'::TEXT;
END;
$$;

UPDATE discordsh.listings
   SET status = 1
 WHERE kind = 'server' AND status = 2;

-- migrate:down

-- The servers made live here stay live; which were pending is not kept.
CREATE OR REPLACE FUNCTION discordsh.service_submit_server(
    p_owner_id    UUID,
    p_server_id   TEXT,
    p_name        TEXT,
    p_summary     TEXT,
    p_invite_code TEXT,
    p_description TEXT DEFAULT NULL,
    p_icon_url    TEXT DEFAULT NULL,
    p_banner_url  TEXT DEFAULT NULL,
    p_categories  SMALLINT[] DEFAULT '{}',
    p_tags        TEXT[] DEFAULT '{}',
    p_slug        TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_pending_count INTEGER;
BEGIN
    IF p_server_id IS NULL OR p_server_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid server ID format.'::TEXT;
        RETURN;
    END IF;

    IF p_invite_code IS NULL OR p_invite_code !~ '^[a-zA-Z0-9_-]{2,32}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid invite code format.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtext('submit:' || p_owner_id::text));

    SELECT count(*) INTO v_pending_count
      FROM discordsh.listings l
     WHERE l.owner_id = p_owner_id AND l.status = 2;

    IF v_pending_count >= 5 THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Rate limit: max 5 pending submissions. Wait for review or remove a pending listing.'::TEXT;
        RETURN;
    END IF;

    IF EXISTS (SELECT 1 FROM discordsh.listings l WHERE l.listing_id = p_server_id) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server already listed.'::TEXT;
        RETURN;
    END IF;

    INSERT INTO discordsh.listings (
        listing_id, kind, owner_id, slug, name, summary,
        description, icon_url, banner_url, categories, tags
    )
    VALUES (
        p_server_id, 'server', p_owner_id, p_slug, p_name, p_summary,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags
    );

    INSERT INTO discordsh.servers (server_id, invite_code)
    VALUES (p_server_id, p_invite_code);

    RETURN QUERY SELECT true, p_server_id, 'Server submitted for review.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Server ID, slug or invite code already in use.'::TEXT;
END;
$$;

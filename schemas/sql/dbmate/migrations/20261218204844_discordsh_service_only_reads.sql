-- migrate:up

-- ============================================================
-- DISCORDSH — the directory is read through its service functions only.
--
-- anon and authenticated could SELECT four tables over PostgREST. Nothing in
-- the repo does, and that path skips what service_list_listings applies: the
-- NSFW filter and hiding a server whose invite is dead.
--
-- Source of truth: schemas/sql/schema/discordsh/discordsh_servers.sql, discordsh_votes.sql
-- Audit: docs/plans/discordsh-sql-audit/README.md (section 5)
-- ============================================================

DROP POLICY public_select_active ON discordsh.listings;
DROP POLICY public_select_active ON discordsh.servers;
DROP POLICY public_select_active ON discordsh.bots;
DROP POLICY public_select_active ON discordsh.listing_vote_months;

REVOKE ALL ON discordsh.listings, discordsh.servers, discordsh.bots, discordsh.listing_vote_months
    FROM anon, authenticated;
REVOKE USAGE ON SCHEMA discordsh FROM anon, authenticated;

-- migrate:down

GRANT USAGE ON SCHEMA discordsh TO anon, authenticated;
GRANT SELECT (listing_id, kind, slug, name, summary, description, icon_url,
              banner_url, categories, tags, vote_count, status, verified_at,
              created_at, updated_at, bumped_at, language, featured_until)
    ON discordsh.listings TO anon, authenticated;
GRANT SELECT ON discordsh.servers, discordsh.bots, discordsh.listing_vote_months TO anon, authenticated;
GRANT SELECT (presence_count, refreshed_at) ON discordsh.servers TO anon, authenticated;

CREATE POLICY public_select_active ON discordsh.listings
    FOR SELECT TO anon, authenticated
    USING (status = 1);
CREATE POLICY public_select_active ON discordsh.servers
    FOR SELECT TO anon, authenticated
    USING (EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = servers.server_id AND l.status = 1
    ));
CREATE POLICY public_select_active ON discordsh.bots
    FOR SELECT TO anon, authenticated
    USING (EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = bots.bot_id AND l.status = 1
    ));
CREATE POLICY public_select_active ON discordsh.listing_vote_months
    FOR SELECT TO anon, authenticated
    USING (EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = listing_vote_months.listing_id AND l.status = 1
    ));

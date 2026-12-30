-- migrate:up

-- Round 3 of docs/plans/sql-migration-audit: the meme tables take writes
-- straight from signed-in clients, and four of those writes went around the
-- rules the service RPCs keep. No meme has been published yet.

-- An author could change what a published meme shows without it being
-- reviewed again. Named to fire after trigger_memes_status_transition, which
-- would refuse a client's own 3 -> 2.
CREATE OR REPLACE FUNCTION meme.rereview_edited_memes()
RETURNS TRIGGER AS $$
BEGIN
    IF current_setting('role') = 'service_role' THEN RETURN NEW; END IF;
    IF OLD.status IN (2, 3) AND NEW.status = OLD.status AND (
           NEW.asset_url     IS DISTINCT FROM OLD.asset_url
        OR NEW.thumbnail_url IS DISTINCT FROM OLD.thumbnail_url
        OR NEW.title         IS DISTINCT FROM OLD.title
        OR NEW.captions      IS DISTINCT FROM OLD.captions
        OR NEW.tags          IS DISTINCT FROM OLD.tags
        OR NEW.alt_text      IS DISTINCT FROM OLD.alt_text
        OR NEW.source_url    IS DISTINCT FROM OLD.source_url
        OR NEW.format        IS DISTINCT FROM OLD.format
        OR NEW.template_id   IS DISTINCT FROM OLD.template_id
    ) THEN
        NEW.status := 2;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql SECURITY DEFINER SET search_path = '';

DROP TRIGGER IF EXISTS trigger_memes_unpublish_on_edit ON meme.memes;
CREATE TRIGGER trigger_memes_unpublish_on_edit BEFORE UPDATE ON meme.memes
    FOR EACH ROW EXECUTE FUNCTION meme.rereview_edited_memes();

-- The UPDATE guards kept counters and moderation fields out of a client's
-- reach, but an INSERT could start them anywhere.
CREATE OR REPLACE FUNCTION meme.protect_client_insert()
RETURNS TRIGGER AS $$
BEGIN
    IF current_setting('role') = 'service_role' THEN RETURN NEW; END IF;
    IF TG_TABLE_NAME = 'memes' THEN
        NEW.view_count     := 0;
        NEW.reaction_count := 0;
        NEW.share_count    := 0;
        NEW.comment_count  := 0;
        NEW.save_count     := 0;
        NEW.published_at   := NULL;
        NEW.content_hash   := NULL;
    ELSIF TG_TABLE_NAME = 'meme_comments' THEN
        NEW.reaction_count := 0;
        NEW.reply_count    := 0;
    ELSIF TG_TABLE_NAME = 'meme_collections' THEN
        NEW.meme_count := 0;
    ELSIF TG_TABLE_NAME = 'meme_reports' THEN
        NEW.resolved        := false;
        NEW.resolved_by     := NULL;
        NEW.resolution_note := NULL;
        NEW.resolved_at     := NULL;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql SECURITY DEFINER SET search_path = '';

DROP TRIGGER IF EXISTS trigger_memes_protect_insert ON meme.memes;
CREATE TRIGGER trigger_memes_protect_insert BEFORE INSERT ON meme.memes
    FOR EACH ROW EXECUTE FUNCTION meme.protect_client_insert();
DROP TRIGGER IF EXISTS trigger_meme_comments_protect_insert ON meme.meme_comments;
CREATE TRIGGER trigger_meme_comments_protect_insert BEFORE INSERT ON meme.meme_comments
    FOR EACH ROW EXECUTE FUNCTION meme.protect_client_insert();
DROP TRIGGER IF EXISTS trigger_meme_collections_protect_insert ON meme.meme_collections;
CREATE TRIGGER trigger_meme_collections_protect_insert BEFORE INSERT ON meme.meme_collections
    FOR EACH ROW EXECUTE FUNCTION meme.protect_client_insert();
DROP TRIGGER IF EXISTS trigger_meme_reports_protect_insert ON meme.meme_reports;
CREATE TRIGGER trigger_meme_reports_protect_insert BEFORE INSERT ON meme.meme_reports
    FOR EACH ROW EXECUTE FUNCTION meme.protect_client_insert();

-- The reaction counter moves only on INSERT and DELETE, so react, re-point
-- the reaction at another meme, react again lifted one meme's count without
-- bound from a single account.
CREATE OR REPLACE FUNCTION meme.pin_meme_reaction()
RETURNS TRIGGER AS $$
BEGIN
    NEW.meme_id := OLD.meme_id;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql SECURITY DEFINER SET search_path = '';

DROP TRIGGER IF EXISTS trigger_meme_reactions_pin_meme ON meme.meme_reactions;
CREATE TRIGGER trigger_meme_reactions_pin_meme BEFORE UPDATE ON meme.meme_reactions
    FOR EACH ROW EXECUTE FUNCTION meme.pin_meme_reaction();

REVOKE ALL ON FUNCTION meme.rereview_edited_memes() FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION meme.protect_client_insert() FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION meme.pin_meme_reaction() FROM PUBLIC, anon, authenticated;

-- A save named any collection id, so a user could add to someone else's.
ALTER POLICY "authenticated_insert_own_save" ON meme.meme_saves
    WITH CHECK (
        user_id = (select auth.uid())
        AND (collection_id IS NULL OR EXISTS (
            SELECT 1 FROM meme.meme_collections c
             WHERE c.id = collection_id AND c.owner_id = (select auth.uid())))
    );

-- migrate:down

ALTER POLICY "authenticated_insert_own_save" ON meme.meme_saves
    WITH CHECK (user_id = (select auth.uid()));

DROP TRIGGER IF EXISTS trigger_meme_reactions_pin_meme ON meme.meme_reactions;
DROP TRIGGER IF EXISTS trigger_meme_reports_protect_insert ON meme.meme_reports;
DROP TRIGGER IF EXISTS trigger_meme_collections_protect_insert ON meme.meme_collections;
DROP TRIGGER IF EXISTS trigger_meme_comments_protect_insert ON meme.meme_comments;
DROP TRIGGER IF EXISTS trigger_memes_protect_insert ON meme.memes;
DROP TRIGGER IF EXISTS trigger_memes_unpublish_on_edit ON meme.memes;

DROP FUNCTION IF EXISTS meme.pin_meme_reaction();
DROP FUNCTION IF EXISTS meme.protect_client_insert();
DROP FUNCTION IF EXISTS meme.rereview_edited_memes();

-- migrate:up

-- A hidden meme, draft or removed thread hid itself but not what hangs off it:
-- comments, tags, reactions, bids and attachments were readable by anyone who
-- asked for the rows. Each EXISTS runs as the caller, so the parent's own
-- SELECT policy decides.
DROP POLICY IF EXISTS "anon_select_comments" ON meme.meme_comments;
CREATE POLICY "anon_select_comments" ON meme.meme_comments
    FOR SELECT TO anon
    USING (EXISTS (SELECT 1 FROM meme.memes m WHERE m.id = meme_id));

DROP POLICY IF EXISTS "authenticated_select_comments" ON meme.meme_comments;
CREATE POLICY "authenticated_select_comments" ON meme.meme_comments
    FOR SELECT TO authenticated
    USING (
        author_id = (SELECT auth.uid())
        OR EXISTS (SELECT 1 FROM meme.memes m WHERE m.id = meme_id)
    );

DROP POLICY IF EXISTS thread_tags_public_read ON forum.thread_tags;
CREATE POLICY thread_tags_public_read ON forum.thread_tags
    FOR SELECT TO anon, authenticated
    USING (EXISTS (SELECT 1 FROM forum.threads t WHERE t.id = thread_id));

DROP POLICY IF EXISTS auction_bids_public_read ON forum.auction_bids;
CREATE POLICY auction_bids_public_read ON forum.auction_bids
    FOR SELECT TO anon, authenticated
    USING (EXISTS (SELECT 1 FROM forum.threads t WHERE t.id = thread_id));

DROP POLICY IF EXISTS reactions_public_read ON forum.reactions;
CREATE POLICY reactions_public_read ON forum.reactions
    FOR SELECT TO anon, authenticated
    USING (
        (parent_kind = 'thread' AND EXISTS (SELECT 1 FROM forum.threads t WHERE t.id = parent_id))
        OR (parent_kind = 'comment' AND EXISTS (SELECT 1 FROM forum.comments c WHERE c.id = parent_id))
    );

DROP POLICY IF EXISTS attachments_public_read ON forum.attachments;
CREATE POLICY attachments_public_read ON forum.attachments
    FOR SELECT TO anon, authenticated
    USING (
        (parent_kind = 'thread' AND EXISTS (SELECT 1 FROM forum.threads t WHERE t.id = parent_id))
        OR (parent_kind = 'comment' AND EXISTS (SELECT 1 FROM forum.comments c WHERE c.id = parent_id))
        OR (parent_kind = 'space' AND EXISTS (SELECT 1 FROM forum.spaces s WHERE s.id::TEXT = parent_id))
        OR parent_kind = 'user'
    );

-- migrate:down

-- The protection stays: undoing it is how hidden rows would be readable again.
SELECT 1;

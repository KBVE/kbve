-- migrate:up

-- From the first production advisor run: 59 foreign keys in our schemas had
-- no index leading with their columns (unindexed_foreign_keys), so a delete
-- or key update on the referenced row, and any join along the key, scanned
-- the whole referencing table. The largest is referral.click at ~7k rows,
-- so plain CREATE INDEX inside the migration takes milliseconds; nothing here
-- needs CONCURRENTLY. Windmill's own 20 are left to Windmill. Each is guarded
-- so a replica missing a table still applies.

DO $$
DECLARE
    r RECORD;
BEGIN
    FOR r IN SELECT * FROM (VALUES
        ('discordsh', 'bots', 'bots_bot_id_kind_fkey_idx', 'bot_id, kind'),
        ('discordsh', 'moderation_log', 'moderation_log_actor_id_fkey_idx', 'actor_id'),
        ('discordsh', 'reports', 'reports_resolved_by_fkey_idx', 'resolved_by'),
        ('discordsh', 'servers', 'servers_server_id_kind_fkey_idx', 'server_id, kind'),
        ('discordsh', 'vanities', 'vanities_listing_id_fkey_idx', 'listing_id'),
        ('forum', 'bookmarks', 'bookmarks_thread_id_fkey_idx', 'thread_id'),
        ('forum', 'comments', 'comments_quoted_comment_id_fkey_idx', 'quoted_comment_id'),
        ('forum', 'notifications', 'notifications_actor_id_fkey_idx', 'actor_id'),
        ('forum', 'reports', 'reports_resolved_by_fkey_idx', 'resolved_by'),
        ('forum', 'tags', 'tags_created_by_fkey_idx', 'created_by'),
        ('forum', 'thread_listings', 'thread_listings_added_by_fkey_idx', 'added_by'),
        ('forum', 'thread_listings', 'thread_listings_removed_by_fkey_idx', 'removed_by'),
        ('forum', 'threads', 'threads_accepted_comment_id_fkey_idx', 'accepted_comment_id'),
        ('forum', 'threads', 'threads_cross_posted_from_thread_id_fkey_idx', 'cross_posted_from_thread_id'),
        ('forum', 'threads', 'threads_quoted_thread_id_fkey_idx', 'quoted_thread_id'),
        ('inventory', 'bridge_receipt', 'bridge_receipt_game_id_fkey_idx', 'game_id'),
        ('inventory', 'bridge_receipt', 'bridge_receipt_bridge_request_id_game_id_fkey_idx', 'bridge_request_id, game_id'),
        ('inventory', 'bridge_request', 'bridge_request_receipt_tx_hash_fkey_idx', 'receipt_tx_hash'),
        ('jobboard', 'audit_log', 'audit_log_actor_id_fkey_idx', 'actor_id'),
        ('jobboard', 'conversation_participants', 'conversation_participants_conversation_id_last_read_message_id_', 'conversation_id, last_read_message_id'),
        ('jobboard', 'conversations', 'conversations_gig_id_fkey_idx', 'gig_id'),
        ('jobboard', 'gig_taxonomy', 'gig_taxonomy_gig_id_vertical_id_fkey_idx', 'gig_id, vertical_id'),
        ('jobboard', 'gig_taxonomy', 'gig_taxonomy_taxonomy_id_vertical_id_fkey_idx', 'taxonomy_id, vertical_id'),
        ('jobboard', 'member_applications', 'member_applications_reviewed_by_fkey_idx', 'reviewed_by'),
        ('jobboard', 'messages', 'messages_conversation_id_sender_participant_id_fkey_idx', 'conversation_id, sender_participant_id'),
        ('jobboard', 'portfolio_items', 'portfolio_items_vertical_id_fkey_idx', 'vertical_id'),
        ('jobboard', 'portfolio_tags', 'portfolio_tags_portfolio_item_id_vertical_id_fkey_idx', 'portfolio_item_id, vertical_id'),
        ('jobboard', 'portfolio_tags', 'portfolio_tags_taxonomy_id_vertical_id_fkey_idx', 'taxonomy_id, vertical_id'),
        ('jobboard', 'reports', 'reports_reporter_id_fkey_idx', 'reporter_id'),
        ('jobboard', 'reviews', 'reviews_reviewer_id_fkey_idx', 'reviewer_id'),
        ('jobboard', 'talent_taxonomy', 'talent_taxonomy_taxonomy_id_vertical_id_fkey_idx', 'taxonomy_id, vertical_id'),
        ('jobboard', 'talent_taxonomy', 'talent_taxonomy_user_id_vertical_id_fkey_idx', 'user_id, vertical_id'),
        ('mail', 'discord_reads', 'discord_reads_user_id_fkey_idx', 'user_id'),
        ('mail', 'messages', 'messages_from_user_id_fkey_idx', 'from_user_id'),
        ('mc', 'lot_build_log', 'lot_build_log_schematic_id_before_fkey_idx', 'schematic_id_before'),
        ('meme', 'battle_results', 'battle_results_winner_id_fkey_idx', 'winner_id'),
        ('meme', 'meme_collections', 'meme_collections_cover_meme_id_fkey_idx', 'cover_meme_id'),
        ('meme', 'meme_reports', 'meme_reports_resolved_by_fkey_idx', 'resolved_by'),
        ('ows', 'abilities', 'abilities_customerguid_abilitytypeid_fkey_idx', 'customerguid, abilitytypeid'),
        ('ows', 'charabilitybarabilities', 'charabilitybarabilities_customerguid_charabilitybarid_fkey_idx', 'customerguid, charabilitybarid'),
        ('ows', 'charabilitybarabilities', 'charabilitybarabilities_customerguid_charhasabilitiesid_fkey_id', 'customerguid, charhasabilitiesid'),
        ('ows', 'charhasabilities', 'charhasabilities_customerguid_characterid_fkey_idx', 'customerguid, characterid'),
        ('ows', 'defaultcustomcharacterdata', 'defaultcustomcharacterdata_defaultcharactervaluesid_customergui', 'defaultcharactervaluesid, customerguid'),
        ('ows', 'playergroup', 'playergroup_playergrouptypeid_fkey_idx', 'playergrouptypeid'),
        ('referral', 'click', 'click_target_slug_fkey_idx', 'target_slug'),
        ('referral', 'user_target', 'user_target_target_slug_fkey_idx', 'target_slug'),
        ('rentearth', 'chunk_modifications', 'chunk_modifications_modified_by_fkey_idx', 'modified_by'),
        ('staff', 'members', 'members_last_granted_by_fkey_idx', 'last_granted_by'),
        ('store', 'order', 'order_product_id_fkey_idx', 'product_id'),
        ('store', 'order', 'order_twin_item_id_fkey_idx', 'twin_item_id'),
        ('store', 'order', 'order_product_id_variant_id_fkey_idx', 'product_id, variant_id'),
        ('store', 'purchase', 'purchase_item_id_fkey_idx', 'item_id'),
        ('store', 'purchase', 'purchase_product_id_fkey_idx', 'product_id'),
        ('store', 'topup', 'topup_pack_id_credits_granted_amount_cents_currency_fiat_fkey_i', 'pack_id, credits_granted, amount_cents, currency_fiat'),
        ('store', 'topup', 'topup_pack_id_fkey_idx', 'pack_id'),
        ('wallet', 'bid', 'bid_escrow_ledger_id_fkey_idx', 'escrow_ledger_id'),
        ('wallet', 'bid', 'bid_refund_ledger_id_fkey_idx', 'refund_ledger_id'),
        ('wallet', 'coupon', 'coupon_redeem_ledger_id_fkey_idx', 'redeem_ledger_id'),
        ('wallet', 'listing', 'listing_current_bid_id_fkey_idx', 'current_bid_id')
    ) AS v(sch, tab, idx, cols) LOOP
        IF to_regclass(format('%I.%I', r.sch, r.tab)) IS NOT NULL THEN
            EXECUTE format('CREATE INDEX IF NOT EXISTS %I ON %I.%I (%s)', r.idx, r.sch, r.tab, r.cols);
        END IF;
    END LOOP;
END
$$;

-- migrate:down

DO $$
DECLARE
    r RECORD;
BEGIN
    FOR r IN SELECT * FROM (VALUES
        ('discordsh', 'bots_bot_id_kind_fkey_idx'),
        ('discordsh', 'moderation_log_actor_id_fkey_idx'),
        ('discordsh', 'reports_resolved_by_fkey_idx'),
        ('discordsh', 'servers_server_id_kind_fkey_idx'),
        ('discordsh', 'vanities_listing_id_fkey_idx'),
        ('forum', 'bookmarks_thread_id_fkey_idx'),
        ('forum', 'comments_quoted_comment_id_fkey_idx'),
        ('forum', 'notifications_actor_id_fkey_idx'),
        ('forum', 'reports_resolved_by_fkey_idx'),
        ('forum', 'tags_created_by_fkey_idx'),
        ('forum', 'thread_listings_added_by_fkey_idx'),
        ('forum', 'thread_listings_removed_by_fkey_idx'),
        ('forum', 'threads_accepted_comment_id_fkey_idx'),
        ('forum', 'threads_cross_posted_from_thread_id_fkey_idx'),
        ('forum', 'threads_quoted_thread_id_fkey_idx'),
        ('inventory', 'bridge_receipt_game_id_fkey_idx'),
        ('inventory', 'bridge_receipt_bridge_request_id_game_id_fkey_idx'),
        ('inventory', 'bridge_request_receipt_tx_hash_fkey_idx'),
        ('jobboard', 'audit_log_actor_id_fkey_idx'),
        ('jobboard', 'conversation_participants_conversation_id_last_read_message_id_'),
        ('jobboard', 'conversations_gig_id_fkey_idx'),
        ('jobboard', 'gig_taxonomy_gig_id_vertical_id_fkey_idx'),
        ('jobboard', 'gig_taxonomy_taxonomy_id_vertical_id_fkey_idx'),
        ('jobboard', 'member_applications_reviewed_by_fkey_idx'),
        ('jobboard', 'messages_conversation_id_sender_participant_id_fkey_idx'),
        ('jobboard', 'portfolio_items_vertical_id_fkey_idx'),
        ('jobboard', 'portfolio_tags_portfolio_item_id_vertical_id_fkey_idx'),
        ('jobboard', 'portfolio_tags_taxonomy_id_vertical_id_fkey_idx'),
        ('jobboard', 'reports_reporter_id_fkey_idx'),
        ('jobboard', 'reviews_reviewer_id_fkey_idx'),
        ('jobboard', 'talent_taxonomy_taxonomy_id_vertical_id_fkey_idx'),
        ('jobboard', 'talent_taxonomy_user_id_vertical_id_fkey_idx'),
        ('mail', 'discord_reads_user_id_fkey_idx'),
        ('mail', 'messages_from_user_id_fkey_idx'),
        ('mc', 'lot_build_log_schematic_id_before_fkey_idx'),
        ('meme', 'battle_results_winner_id_fkey_idx'),
        ('meme', 'meme_collections_cover_meme_id_fkey_idx'),
        ('meme', 'meme_reports_resolved_by_fkey_idx'),
        ('ows', 'abilities_customerguid_abilitytypeid_fkey_idx'),
        ('ows', 'charabilitybarabilities_customerguid_charabilitybarid_fkey_idx'),
        ('ows', 'charabilitybarabilities_customerguid_charhasabilitiesid_fkey_id'),
        ('ows', 'charhasabilities_customerguid_characterid_fkey_idx'),
        ('ows', 'defaultcustomcharacterdata_defaultcharactervaluesid_customergui'),
        ('ows', 'playergroup_playergrouptypeid_fkey_idx'),
        ('referral', 'click_target_slug_fkey_idx'),
        ('referral', 'user_target_target_slug_fkey_idx'),
        ('rentearth', 'chunk_modifications_modified_by_fkey_idx'),
        ('staff', 'members_last_granted_by_fkey_idx'),
        ('store', 'order_product_id_fkey_idx'),
        ('store', 'order_twin_item_id_fkey_idx'),
        ('store', 'order_product_id_variant_id_fkey_idx'),
        ('store', 'purchase_item_id_fkey_idx'),
        ('store', 'purchase_product_id_fkey_idx'),
        ('store', 'topup_pack_id_credits_granted_amount_cents_currency_fiat_fkey_i'),
        ('store', 'topup_pack_id_fkey_idx'),
        ('wallet', 'bid_escrow_ledger_id_fkey_idx'),
        ('wallet', 'bid_refund_ledger_id_fkey_idx'),
        ('wallet', 'coupon_redeem_ledger_id_fkey_idx'),
        ('wallet', 'listing_current_bid_id_fkey_idx')
    ) AS v(sch, idx) LOOP
        EXECUTE format('DROP INDEX IF EXISTS %I.%I', r.sch, r.idx);
    END LOOP;
END
$$;

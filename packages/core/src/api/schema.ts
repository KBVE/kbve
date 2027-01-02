/**
 * Auto-generated from apps/kbve/web/src/data/openapi.json by `moon run data-codegen:sync-openapi`.
 * Do not edit.
 */

export interface paths {
    "/api/v1/forum/c/{comment_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /**
         * DELETE /api/v1/forum/c/{comment_id} — staff remove.
         *     axum checks staff at the JWT layer first, then forwards to the
         *     `service_staff_remove_comment` RPC which re-checks at the SQL layer.
         */
        delete: operations["api_remove_comment"];
        options?: never;
        head?: never;
        /**
         * PATCH /api/v1/forum/c/{comment_id} — author edit-own.
         *     SQL `service_edit_comment` re-checks author ownership.
         */
        patch: operations["api_edit_comment"];
        trace?: never;
    };
    "/api/v1/forum/c/{comment_id}/moderate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /** PATCH /api/v1/forum/c/{comment_id}/moderate — staff overwrite body. */
        patch: operations["api_staff_edit_comment"];
        trace?: never;
    };
    "/api/v1/forum/spaces": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * GET /api/v1/forum/spaces — JSON list of active spaces.
         *     Drives the astro-kbve build-time spaces.json artifact.
         */
        get: operations["api_list_spaces"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/forum/t/{slug_or_id}/comments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** POST /api/v1/forum/t/{slug_or_id}/comments — Bearer-authed comment. */
        post: operations["api_create_comment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/forum/tags": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * GET /api/v1/forum/tags — JSON list of popularity-sorted tags.
         *     Drives the astro-kbve build-time top-tags fetch.
         */
        get: operations["api_list_tags"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/forum/threads": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * POST /api/v1/forum/threads — Bearer-authed thread creation.
         *     Body: `{ space_slug, title, body, thread_type }`.
         */
        post: operations["api_create_thread"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/market/listings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/market/listings` — paged active listings, public/anon. */
        get: operations["list_active"];
        put?: never;
        /**
         * `POST /api/v1/market/listings` — create a listing. Returns the new
         *     listing_id. Idempotent on `idempotency_key` — replays return the same id.
         */
        post: operations["create_listing"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/market/listings/{listing_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/market/listings/:id` — listing detail + up to 50 recent bids. */
        get: operations["listing_detail"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/market/listings/{listing_id}/bid": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/market/listings/:id/bid` — place a bid. Returns the new
         *     bid_id. Bid funds are debited and held in escrow.
         */
        post: operations["place_bid"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/market/listings/{listing_id}/buy-now": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/market/listings/:id/buy-now` — buy a listing at its
         *     `buy_now_price`. Returns the buyer ledger_id.
         */
        post: operations["buy_now"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/market/listings/{listing_id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/market/listings/:id/cancel` — cancel an active listing.
         *     Seller-only. Refunds the current high bidder's escrow.
         */
        post: operations["cancel_listing"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/market/me/bids": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/market/me/bids` — caller's bids across listings. */
        get: operations["me_bids"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/market/me/listings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/market/me/listings` — caller's listings (seller scope). */
        get: operations["me_listings"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/me/active": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/mc/lots/me/active` — caller-owned lots in `state IN (1, 2)`. */
        get: operations["list_my_active"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/builds-open": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/mc/lots/builds-open` — whether a lot build can be ordered now. While it is false, an order is refused with 409 and not charged. */
        get: operations["builds_open"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/me/builds": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/mc/lots/me/builds` — caller's build and demolish jobs, newest first, with how each ended and whether its price was refunded. */
        get: operations["list_my_builds"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/me/purchase": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** `POST /api/v1/mc/lots/me/purchase` — buy a vacant lot. */
        post: operations["me_purchase"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/me/queue-build": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** `POST /api/v1/mc/lots/me/queue-build` — queue a schematic build on the caller's lot. */
        post: operations["me_queue_build"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/me/queue-demolish": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** `POST /api/v1/mc/lots/me/queue-demolish` — queue a demolish of a built lot. */
        post: operations["me_queue_demolish"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/me/transitional": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/mc/lots/me/transitional` — caller-owned lots in `state IN (3, 4)`. */
        get: operations["list_my_transitional"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/schematics": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/mc/lots/schematics` — public catalog. */
        get: operations["list_schematics"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/vacant": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/mc/lots/vacant` — paginated vacant lots in a world. */
        get: operations["list_vacant"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/lots/viewport": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/mc/lots/viewport` — bounding-box map RPC. */
        get: operations["list_viewport"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/players": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * MC players API endpoint — returns online player list with UUIDs and skin URLs.
         *     Data is cached and refreshed every 15s via RCON background task.
         */
        get: operations["mc_players_handler"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mc/textures/{hash}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * MC texture proxy — fetches skin PNGs from textures.minecraft.net.
         *     Hash must be 60-64 hex characters. Responses are immutably cached (24h).
         */
        get: operations["mc_texture_handler"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/me": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * GET /api/v1/me — Bearer-authed identity probe. Returns
         *     `{user_id, username, is_staff}`. Used by the compose page to
         *     gate the form (signed-in + has-username before submit) and by
         *     any client surface that needs to mirror user state.
         */
        get: operations["api_me"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/me/staff": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["api_me_staff"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/osrs/{item_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * OSRS API endpoint — returns item price data as JSON.
         *     Supports both numeric IDs and item names. Cache refreshes every 60s.
         */
        get: operations["osrs_api_handler"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/profile/me": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Authenticated profile endpoint — returns the caller's profile.
         *     Requires Bearer token in Authorization header.
         */
        get: operations["profile_me_handler"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/profile/username": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Set username endpoint — creates username for authenticated user.
         *     Validates at axum level, then defers to the proxy_add_username RPC.
         */
        post: operations["set_username_handler"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/profile/{username}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Profile API endpoint — a member's public profile: names, avatars,
         *     Discord role names and their RentEarth character's name and level.
         */
        get: operations["profile_api_handler"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/me/balance": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * `GET /api/v1/wallet/me/balance` — returns the caller's wallet balance.
         *     Lazily provisions the wallet account + welcome coupon on first call.
         */
        get: operations["me_balance"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/me/coupons": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * `GET /api/v1/wallet/me/coupons` — returns the caller's coupons
         *     (unredeemed + history).
         */
        get: operations["me_coupons"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/me/ledger": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** `GET /api/v1/wallet/me/ledger` — caller-scoped `wallet.ledger` page. */
        get: operations["me_ledger"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/me/redeem-coupon": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/wallet/me/redeem-coupon` — redeem one of the caller's coupons.
         *     Ownership-checked + idempotent at the coupon layer.
         */
        post: operations["me_redeem_coupon"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/service/balance/{user_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * `GET /api/v1/wallet/service/balance/{user_id}` — read another user's
         *     wallet balance from a trusted backend (mc server). Same response shape
         *     as `/api/v1/wallet/me/balance`, but identity comes from the path
         *     instead of the bearer's `sub`. Service-role only.
         */
        get: operations["service_balance"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/service/credit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/wallet/service/credit` — credit a positive delta to any
         *     account. Returns the resulting ledger id. Idempotent: replays with the
         *     same `idempotency_key` return the original id; mismatched payloads on
         *     the same key raise `409 replay_mismatch`.
         */
        post: operations["service_credit"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/service/credit-user": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/wallet/service/credit-user` — credit keyed on Supabase
         *     user_id rather than wallet account_id. Resolves (or creates) the
         *     account first via `wallet.proxy_ensure_user_account`, then runs the
         *     regular service_credit path. Idempotent with the same key.
         * @description Designed for the MC mod daily-login flow + edge-function callers that
         *     only know a user_id.
         */
        post: operations["service_credit_user"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/service/debit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/wallet/service/debit` — deduct from an account. Raises
         *     `402 insufficient_funds` if the balance would go negative.
         */
        post: operations["service_debit"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/service/redeem-coupon": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/wallet/service/redeem-coupon` — redeem a coupon on behalf
         *     of any account. Service-side variant of the user proxy; useful for
         *     admin grants or backend-initiated redemptions.
         */
        post: operations["service_redeem_coupon"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/service/revoke-coupon": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/wallet/service/revoke-coupon` — admin clawback. Cannot
         *     revoke a redeemed coupon (funds already out). Idempotent: revoking an
         *     already-revoked coupon returns `{revoked: false}` without raising.
         */
        post: operations["service_revoke_coupon"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/service/transfer": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * `POST /api/v1/wallet/service/transfer` — atomic debit + credit. Locks
         *     both accounts in canonical UUID order to eliminate the A↔B deadlock vector.
         */
        post: operations["service_transfer"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/wallet/service/verify-balance/{account_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * `GET /api/v1/wallet/service/verify-balance/:account_id` — compare stored
         *     balance vs ledger sum per currency. Run periodically or after suspected
         *     corruption. `ok=true` means consistent.
         */
        get: operations["service_verify_balance"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/health": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["health"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        BalanceDto: {
            /** Format: uuid */
            account_id: string;
            /** Format: int64 */
            credits: number;
            /** Format: int64 */
            khash: number;
            updated_at: string;
        };
        BuildIdDto: {
            build_id: string;
        };
        BuyNowBody: {
            /** Format: uuid */
            idempotency_key: string;
        };
        CancelListingBody: {
            reason?: string | null;
        };
        CouponDto: {
            /** Format: int64 */
            coupon_id: number;
            expires_at?: string | null;
            granted_at: string;
            redeemed_at?: string | null;
            reward_kind: string;
            reward_payload: unknown;
            status: string;
            template_code: string;
            template_label: string;
        };
        CreateCommentBody: {
            body: string;
            parent_comment_id?: string | null;
        };
        CreateListingBody: {
            /** Format: int64 */
            buy_now_price?: number | null;
            /** Format: date-time */
            expires_at: string;
            /**
             * Format: uuid
             * @description Caller-supplied. Replays return the original listing_id.
             */
            idempotency_key: string;
            /** Format: int64 */
            min_bid?: number | null;
            /**
             * Format: int64
             * @description None / src.qty = whole row; smaller = split.
             */
            qty?: number | null;
            /**
             * Format: uuid
             * @description inventory.item id the seller owns in `held` state.
             */
            src_item_id: string;
        };
        CreateThreadBody: {
            body: string;
            space_slug: string;
            thread_type?: string;
            title: string;
        };
        /** @description Discord-specific information extracted from provider data */
        DiscordInfo: {
            avatar_url?: string | null;
            /** @description User's nickname in the KBVE guild (if set) */
            guild_nickname?: string | null;
            id: string;
            /** @description Whether the user is boosting the server */
            is_boosting?: boolean | null;
            /** @description Whether the user is a member of the KBVE Discord guild */
            is_guild_member?: boolean | null;
            /** @description When the user joined the KBVE guild (ISO8601 timestamp) */
            joined_at?: string | null;
            /** @description Role IDs the user has in the KBVE guild */
            role_ids: string[];
            /** @description Role names resolved from role IDs (cached on server startup) */
            role_names: string[];
            username?: string | null;
        };
        EditCommentBody: {
            body: string;
            /**
             * @description Optional moderator reason — only honored on the staff-edit /
             *     staff-remove paths. Inline text, sanitized as a title-like field.
             */
            reason?: string | null;
        };
        /** @description GitHub-specific information extracted from provider data */
        GithubInfo: {
            avatar_url?: string | null;
            id: string;
            username?: string | null;
        };
        HealthResponse: {
            status: string;
            version: string;
        };
        LedgerPageDto: {
            next_cursor?: null | components["schemas"]["NextCursorDto"];
            rows: components["schemas"]["LedgerRowDto"][];
        };
        LedgerRowDto: {
            /** Format: int64 */
            balance_after: number;
            created_at: string;
            currency: string;
            /** Format: int64 */
            delta: number;
            /** Format: int64 */
            ledger_id: number;
            reason?: string | null;
            /** Format: int64 */
            ref_id?: number | null;
            ref_type?: string | null;
            source_kind: string;
        };
        MarketIdDto: {
            /**
             * Format: int64
             * @description listing_id (create) / bid_id (bid) / ledger_id (buy-now).
             */
            id: number;
        };
        MarketListingDetailDto: {
            /**
             * @description JSONB array of up to 50 most recent bids. Bidder UUIDs, ledger ids,
             *     and settled_at are redacted by the SQL proxy.
             */
            bids: unknown;
            /** Format: int64 */
            buy_now_price?: number | null;
            created_at: string;
            currency: string;
            /** Format: int64 */
            current_bid?: number | null;
            /** Format: int64 */
            current_bid_id?: number | null;
            expires_at: string;
            item_ref: unknown;
            /** Format: int64 */
            listing_id: number;
            listing_status: string;
            /** Format: int64 */
            min_bid?: number | null;
            /** Format: uuid */
            seller_account: string;
            settled_at?: string | null;
            updated_at: string;
        };
        MarketListingDto: {
            /** Format: int64 */
            buy_now_price?: number | null;
            created_at: string;
            currency: string;
            /** Format: int64 */
            current_bid?: number | null;
            expires_at: string;
            item_ref: unknown;
            /** Format: int64 */
            listing_id: number;
            /** Format: int64 */
            min_bid?: number | null;
            /** Format: uuid */
            seller_account: string;
        };
        MarketMyBidDto: {
            /** Format: int64 */
            amount: number;
            /** Format: int64 */
            bid_id: number;
            bid_status: string;
            /** Format: int64 */
            escrow_ledger_id: number;
            /** Format: int64 */
            listing_id: number;
            placed_at: string;
            /** Format: int64 */
            refund_ledger_id?: number | null;
            settled_at?: string | null;
        };
        MarketMyListingDto: {
            /** Format: int64 */
            buy_now_price?: number | null;
            /** Format: uuid */
            buyer_account?: string | null;
            created_at: string;
            currency: string;
            /** Format: int64 */
            current_bid?: number | null;
            /** Format: uuid */
            current_bid_account?: string | null;
            expires_at: string;
            item_ref: unknown;
            /** Format: int64 */
            listing_id: number;
            listing_status: string;
            /** Format: int64 */
            min_bid?: number | null;
            settled_at?: string | null;
        };
        NextCursorDto: {
            before_created_at: string;
            /** Format: int64 */
            before_id: number;
        };
        OwnedLotDto: {
            /** Format: int32 */
            anchor_y: number;
            /** Format: int32 */
            block_x_max: number;
            /** Format: int32 */
            block_x_min: number;
            /** Format: int32 */
            block_z_max: number;
            /** Format: int32 */
            block_z_min: number;
            /** Format: int32 */
            chunk_area: number;
            /** Format: int32 */
            chunk_x_max: number;
            /** Format: int32 */
            chunk_x_min: number;
            /** Format: int32 */
            chunk_z_max: number;
            /** Format: int32 */
            chunk_z_min: number;
            current_schematic_id?: string | null;
            lot_id: string;
            /** Format: int64 */
            price_credits: number;
            /** Format: int64 */
            price_khash: number;
            /** Format: int32 */
            state: number;
        };
        /** @description The caller's own profile: the public profile plus the account ids. With profile_exists false, only user_id, email, role and message are set */
        OwnerProfile: {
            connected_providers?: string[];
            discord?: components["schemas"]["DiscordInfo"];
            email?: string | null;
            github?: components["schemas"]["GithubInfo"];
            message?: string;
            profile_exists: boolean;
            provider_count?: number;
            rentearth?: components["schemas"]["PublicRentEarth"];
            role?: string | null;
            twitch?: components["schemas"]["TwitchInfo"];
            user_id: string;
            username?: string;
        };
        PlaceBidBody: {
            /** Format: int64 */
            amount: number;
            /** Format: uuid */
            idempotency_key: string;
        };
        PublicDiscord: {
            avatar_url?: string | null;
            is_guild_member?: boolean | null;
            role_names: string[];
            username?: string | null;
        };
        PublicGithub: {
            avatar_url?: string | null;
            username?: string | null;
        };
        /** @description What anyone may read about a member: names, avatars and public badges */
        PublicProfile: {
            /** @description Linked providers among discord, github, twitch and rentearth, in that order */
            connected_providers: string[];
            discord?: components["schemas"]["PublicDiscord"];
            github?: components["schemas"]["PublicGithub"];
            provider_count: number;
            rentearth?: components["schemas"]["PublicRentEarth"];
            twitch?: components["schemas"]["PublicTwitch"];
            username: string;
        };
        PublicRentEarth: {
            /** @description The character played most recently */
            active_character?: null | {
                summary: {
                    display_name: string;
                    /** Format: int32 */
                    level: number;
                };
            };
        };
        PublicTwitch: {
            avatar_url?: string | null;
            is_live?: boolean | null;
            username?: string | null;
        };
        PlayerBuildDto: {
            build_id: string;
            lot_id: string;
            /**
             * Format: int32
             * @description 0 build, 1 demolish
             */
            action_kind: number;
            schematic_id?: string | null;
            /**
             * Format: int32
             * @description 0 queued, 1 applied, 2 failed, 3 claimed, 4 cancelled
             */
            apply_state: number;
            /** Format: int64 */
            price_credits: number;
            /** Format: int64 */
            price_khash: number;
            /** Format: date-time */
            queued_at: string;
            /** Format: date-time */
            applied_at?: string | null;
            /** Format: date-time */
            failed_at?: string | null;
            /** Format: date-time */
            refunded_at?: string | null;
        };
        PurchaseLotBody: {
            /**
             * Format: int64
             * @description The credits price the buyer was shown.
             */
            expected_credits: number;
            /**
             * Format: int64
             * @description The khash price the buyer was shown.
             */
            expected_khash: number;
            /** Format: uuid */
            idempotency_key: string;
            lot_id: string;
        };
        PurchaseLotDto: {
            purchase_id: string;
        };
        QueueBuildBody: {
            /** Format: uuid */
            idempotency_key: string;
            lot_id: string;
            schematic_id: string;
        };
        QueueDemolishBody: {
            /** Format: uuid */
            idempotency_key: string;
            lot_id: string;
        };
        RedeemCouponBody: {
            /** Format: int64 */
            coupon_id: number;
            /**
             * Format: uuid
             * @description Caller-supplied UUID. Retries with the same key replay the same
             *     redemption and return the original ledger_id.
             */
            idempotency_key: string;
        };
        RedeemCouponDto: {
            /** Format: int64 */
            ledger_id: number;
            reward_kind: string;
            reward_payload: unknown;
            success: boolean;
        };
        SchematicDto: {
            category: string;
            /** Format: int32 */
            dims_x: number;
            /** Format: int32 */
            dims_y: number;
            /** Format: int32 */
            dims_z: number;
            name: string;
            /** Format: int64 */
            price_credits: number;
            /** Format: int64 */
            price_khash: number;
            schematic_id: string;
            /** Format: int32 */
            tier: number;
        };
        ServiceCreditBody: {
            /** Format: uuid */
            account_id: string;
            /**
             * Format: int64
             * @description Positive amount in smallest unit (1 credit / 1 khash).
             */
            amount: number;
            /** @description `credits` or `khash`. Non-convertible currencies. */
            currency: string;
            /**
             * Format: uuid
             * @description Caller-supplied. Replay-safe with payload-mismatch detection.
             */
            idempotency_key: string;
            reason?: string | null;
            /** Format: int64 */
            ref_id?: number | null;
            ref_type?: string | null;
            /**
             * @description One of: reward, purchase, refund, admin, coupon, market_buy,
             *     market_sell, market_fee, transfer.
             */
            source_kind: string;
        };
        /**
         * @description Variant of [`ServiceCreditBody`] keyed on Supabase `user_id` instead of
         *     the wallet `account_id`. Used by service callers (MC mod daily reward,
         *     edge functions) that know the user but not their wallet account UUID.
         *     The handler resolves the account on first call (creating it + welcome
         *     coupon if missing) before delegating to the regular credit path.
         */
        ServiceCreditUserBody: {
            /** Format: int64 */
            amount: number;
            currency: string;
            /** Format: uuid */
            idempotency_key: string;
            reason?: string | null;
            /** Format: int64 */
            ref_id?: number | null;
            ref_type?: string | null;
            source_kind: string;
            /** Format: uuid */
            user_id: string;
        };
        ServiceCreditUserDto: {
            /** Format: uuid */
            account_id: string;
            /** Format: int64 */
            ledger_id: number;
        };
        ServiceLedgerDto: {
            /** Format: int64 */
            ledger_id: number;
        };
        ServiceRedeemCouponBody: {
            /** Format: int64 */
            coupon_id: number;
            /** Format: uuid */
            idempotency_key: string;
        };
        ServiceRevokeCouponBody: {
            /** Format: int64 */
            coupon_id: number;
            reason?: string | null;
        };
        ServiceRevokeDto: {
            revoked: boolean;
        };
        ServiceTransferBody: {
            /** Format: int64 */
            amount: number;
            currency: string;
            /** Format: uuid */
            from_account: string;
            /** Format: uuid */
            idempotency_key: string;
            reason?: string | null;
            /** Format: int64 */
            ref_id?: number | null;
            ref_type?: string | null;
            source_kind: string;
            /** Format: uuid */
            to_account: string;
        };
        ServiceVerifyBalanceDto: {
            /** Format: uuid */
            account_id: string;
            /** Format: int64 */
            ledger_credits: number;
            /** Format: int64 */
            ledger_khash: number;
            ok: boolean;
            /** Format: int64 */
            stored_credits: number;
            /** Format: int64 */
            stored_khash: number;
        };
        /** @description Request body for setting username */
        SetUsernameRequest: {
            username: string;
        };
        /** @description Twitch-specific information extracted from provider data */
        TwitchInfo: {
            avatar_url?: string | null;
            id: string;
            /** @description Whether the user is currently live streaming */
            is_live?: boolean | null;
            username?: string | null;
        };
        VacantLotDto: {
            /** Format: int32 */
            anchor_y: number;
            /** Format: int32 */
            block_x_max: number;
            /** Format: int32 */
            block_x_min: number;
            /** Format: int32 */
            block_z_max: number;
            /** Format: int32 */
            block_z_min: number;
            /** Format: int32 */
            chunk_area: number;
            /** Format: int32 */
            chunk_x_max: number;
            /** Format: int32 */
            chunk_x_min: number;
            /** Format: int32 */
            chunk_z_max: number;
            /** Format: int32 */
            chunk_z_min: number;
            lot_id: string;
            /** Format: int64 */
            price_credits: number;
            /** Format: int64 */
            price_khash: number;
        };
        ViewportLotDto: {
            /** Format: int32 */
            anchor_y: number;
            /** Format: int32 */
            block_x_max: number;
            /** Format: int32 */
            block_x_min: number;
            /** Format: int32 */
            block_z_max: number;
            /** Format: int32 */
            block_z_min: number;
            /** Format: int32 */
            chunk_x_max: number;
            /** Format: int32 */
            chunk_x_min: number;
            /** Format: int32 */
            chunk_z_max: number;
            /** Format: int32 */
            chunk_z_min: number;
            current_schematic_id?: string | null;
            is_owned: boolean;
            is_owned_by_me: boolean;
            lot_id: string;
            /** Format: int32 */
            state: number;
        };
    };
    responses: never;
    parameters: never;
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    api_remove_comment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Comment UUID */
                comment_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EditCommentBody"];
            };
        };
        responses: {
            /** @description Removed — `{action_id, comment_id}` */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description RPC validation error */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Caller is not staff */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Upstream staff check error */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Forum service not configured */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    api_edit_comment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Comment UUID */
                comment_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EditCommentBody"];
            };
        };
        responses: {
            /** @description Edit applied — `{comment_id}` */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description RPC validation / author mismatch */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Forum service not configured */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    api_staff_edit_comment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Comment UUID */
                comment_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EditCommentBody"];
            };
        };
        responses: {
            /** @description Moderation edit applied — `{action_id, comment_id}` */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description RPC validation error */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Caller is not staff */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Upstream staff check error */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Forum service not configured */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    api_list_spaces: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Active forum spaces */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description Upstream forum DB error */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Forum service not configured */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    api_create_comment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Thread slug or UUID */
                slug_or_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateCommentBody"];
            };
        };
        responses: {
            /** @description Comment created — `{comment_id, thread_id}` */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description RPC validation error */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Thread not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Upstream forum DB error */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Forum service not configured */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    api_list_tags: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Popularity-sorted tag list */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description Upstream forum DB error */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Forum service not configured */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    api_create_thread: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateThreadBody"];
            };
        };
        responses: {
            /** @description Thread created — `{thread_id}` */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description RPC validation error (title length / username required / etc) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Space slug not found or inactive */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Upstream forum DB error */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Forum service not configured */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_active: {
        parameters: {
            query?: {
                /** @description Page size (1-100, default 25) */
                limit?: number;
                /** @description Keyset cursor: previous page's last created_at (RFC3339) */
                before_created_at?: string;
                /** @description Keyset cursor: previous page's last listing_id */
                before_id?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Active listings page */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MarketListingDto"][];
                };
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    create_listing: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateListingBody"];
            };
        };
        responses: {
            /** @description Listing created */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MarketIdDto"];
                };
            };
            /** @description Invalid payload (price/expiry/ref) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Idempotency replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    listing_detail: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Listing id */
                listing_id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Listing detail */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MarketListingDetailDto"];
                };
            };
            /** @description Listing not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    place_bid: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Listing id */
                listing_id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PlaceBidBody"];
            };
        };
        responses: {
            /** @description Bid placed */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MarketIdDto"];
                };
            };
            /** @description Invalid bid (amount below min_bid / current_bid) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Insufficient funds for escrow */
            402: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Cannot bid on own listing / listing not active */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Listing not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Idempotency replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    buy_now: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Listing id */
                listing_id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["BuyNowBody"];
            };
        };
        responses: {
            /** @description Listing purchased */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MarketIdDto"];
                };
            };
            /** @description Listing has no buy_now_price */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Insufficient funds */
            402: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Cannot buy own listing / listing not active */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Listing not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Idempotency replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    cancel_listing: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Listing id */
                listing_id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CancelListingBody"];
            };
        };
        responses: {
            /** @description Listing cancelled */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Not the seller / listing not active */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Listing not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    me_bids: {
        parameters: {
            query?: {
                /** @description Page size (1-100, default 25) */
                limit?: number;
                /** @description Keyset cursor: previous page's last placed_at (RFC3339) */
                before_placed_at?: string;
                /** @description Keyset cursor: previous page's last bid_id */
                before_id?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Caller's bids */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MarketMyBidDto"][];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    me_listings: {
        parameters: {
            query?: {
                /** @description Page size (1-100, default 25) */
                limit?: number;
                /** @description Keyset cursor: previous page's last created_at (RFC3339) */
                before_created_at?: string;
                /** @description Keyset cursor: previous page's last listing_id */
                before_id?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Caller's listings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MarketMyListingDto"][];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_my_active: {
        parameters: {
            query?: {
                world?: string;
                limit?: number;
                after_chunk_x?: number | null;
                after_chunk_z?: number | null;
                after_lot_id?: string | null;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Owned lots (active) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OwnedLotDto"][];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    builds_open: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Whether builds are open */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": {
                        open: boolean;
                    };
                };
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_my_builds: {
        parameters: {
            query?: {
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Own builds */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PlayerBuildDto"][];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    me_purchase: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PurchaseLotBody"];
            };
        };
        responses: {
            /** @description Purchase recorded */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PurchaseLotDto"];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Insufficient funds */
            402: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot not vacant / replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Not the price the buyer was shown, or none was sent: `price_changed` with `price_credits` and `price_khash` as they are now, and nothing charged */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    me_queue_build: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["QueueBuildBody"];
            };
        };
        responses: {
            /** @description Build job queued */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BuildIdDto"];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot not owned */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot / schematic not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Active job conflict / replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    me_queue_demolish: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["QueueDemolishBody"];
            };
        };
        responses: {
            /** @description Demolish job queued */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BuildIdDto"];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot not owned */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Active job conflict / replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_my_transitional: {
        parameters: {
            query?: {
                world?: string;
                limit?: number;
                after_chunk_x?: number | null;
                after_chunk_z?: number | null;
                after_lot_id?: string | null;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Owned lots (transitional) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OwnedLotDto"][];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_schematics: {
        parameters: {
            query?: {
                /** @description Optional category filter */
                category?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Enabled schematics */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SchematicDto"][];
                };
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_vacant: {
        parameters: {
            query?: {
                world?: string;
                limit?: number;
                after_chunk_x?: number | null;
                after_chunk_z?: number | null;
                after_lot_id?: string | null;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Vacant lots */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VacantLotDto"][];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    list_viewport: {
        parameters: {
            query: {
                world?: string;
                min_chunk_x: number;
                max_chunk_x: number;
                min_chunk_z: number;
                max_chunk_z: number;
                state?: number | null;
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Lots intersecting the viewport */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ViewportLotDto"][];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Lot service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    mc_players_handler: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Currently-online Minecraft players (UUID + skin URL) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description MC player service not configured (RCON env not set) */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    mc_texture_handler: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description 60-64 character hex texture hash from Mojang */
                hash: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description PNG skin texture */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "image/png": unknown;
                };
            };
            /** @description Invalid hash format */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Texture not found upstream */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description MC service not configured */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    api_me: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Caller identity probe (user_id, username, is_staff) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    api_me_staff: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Staff role bundle for caller */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Upstream forum DB error */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    osrs_api_handler: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Numeric OSRS item id or kebab-case item name (e.g. `21012` or `dragon-hunter-crossbow`) */
                item_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Current Grand Exchange price snapshot */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description Item not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description OSRS price service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    profile_me_handler: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Caller's profile (or basic auth info if no profile yet) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OwnerProfile"];
                };
            };
            /** @description Missing / invalid / expired token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Auth or profile service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    set_username_handler: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SetUsernameRequest"];
            };
        };
        responses: {
            /** @description Username set successfully */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description Invalid username format / body */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid / expired token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Username already taken */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Auth or profile service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    profile_api_handler: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Public username (3-24 chars, alphanumeric + underscore, must start with letter) */
                username: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Public profile */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PublicProfile"];
                };
            };
            /** @description Invalid username format */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Profile not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    me_balance: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Caller's balance */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BalanceDto"];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    me_coupons: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Caller's coupons */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CouponDto"][];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    me_ledger: {
        parameters: {
            query?: {
                /** @description Page size; clamped to [1, 100]; default 50 */
                limit?: number;
                /** @description Cursor timestamp (paired with before_id) */
                before_created_at?: string;
                /** @description Cursor id (paired with before_created_at; must be positive) */
                before_id?: number;
                /** @description CSV of wallet.source_kind values; defaults to market_buy,market_sell,market_fee; pass `all` to widen to full ledger */
                source_kinds?: string;
                /** @description credits | khash; omit for both */
                currency?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Caller-scoped ledger page */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LedgerPageDto"];
                };
            };
            /** @description Invalid argument / cursor */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description PgCluster unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    me_redeem_coupon: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RedeemCouponBody"];
            };
        };
        responses: {
            /** @description Redemption result */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RedeemCouponDto"];
                };
            };
            /** @description Invalid argument */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Coupon not redeemable / expired / revoked */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Coupon not found / not owned by caller */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Idempotency replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Reward kind not yet implemented */
            501: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    service_balance: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Supabase user UUID */
                user_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description User's balance */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BalanceDto"];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description service_role required */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    service_credit: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ServiceCreditBody"];
            };
        };
        responses: {
            /** @description Ledger row created */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ServiceLedgerDto"];
                };
            };
            /** @description Invalid currency / source_kind / payload */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description service_role required */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Idempotency replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Overflow / null argument */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    service_credit_user: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ServiceCreditUserBody"];
            };
        };
        responses: {
            /** @description Account resolved + ledger row created */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ServiceCreditUserDto"];
                };
            };
            /** @description Invalid currency / source_kind / payload */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description service_role required */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Idempotency replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Overflow / null argument */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    service_debit: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ServiceCreditBody"];
            };
        };
        responses: {
            /** @description Ledger row created */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ServiceLedgerDto"];
                };
            };
            /** @description Invalid currency / source_kind / payload */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Insufficient funds */
            402: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description service_role required */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Idempotency replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    service_redeem_coupon: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ServiceRedeemCouponBody"];
            };
        };
        responses: {
            /** @description Redemption result */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RedeemCouponDto"];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description service_role required / coupon not redeemable */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Coupon not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Idempotency replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Reward kind not yet implemented */
            501: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    service_revoke_coupon: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ServiceRevokeCouponBody"];
            };
        };
        responses: {
            /** @description Revoke result */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ServiceRevokeDto"];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description service_role required / coupon already redeemed */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Coupon not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    service_transfer: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ServiceTransferBody"];
            };
        };
        responses: {
            /** @description Transfer committed */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Invalid currency / source_kind / payload */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Insufficient funds on source */
            402: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description service_role required */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Idempotency replay mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    service_verify_balance: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Wallet account UUID */
                account_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Balance vs ledger comparison */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ServiceVerifyBalanceDto"];
                };
            };
            /** @description Missing / invalid bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description service_role required */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Account not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Wallet service unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
        };
    };
    health: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Service liveness probe */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HealthResponse"];
                };
            };
        };
    };
}

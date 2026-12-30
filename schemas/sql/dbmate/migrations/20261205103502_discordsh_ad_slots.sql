-- migrate:up

-- ============================================================
-- DISCORDSH — ad slots: labelled places on the site, sold by the week.
--
-- A slot is a surface (home rail, /servers/, /bots/, or one category) with a
-- number of places and a credit price per week. A booking points at one of
-- the buyer's listings for one to four Monday-to-Monday weeks. Each week it
-- holds takes a row in ad_booking_weeks, whose key is what stops a slot
-- selling more places than it has. Every slot starts inactive.
--
-- Source of truth: schemas/sql/schema/discordsh/discordsh_ads.sql
-- Plan: docs/plans/discordsh-ad-slots/README.md
-- Depends on: 20261030130000_discordsh_directory
-- ============================================================

CREATE TABLE discordsh.ad_slots (
    slot_id         SMALLINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    surface         TEXT NOT NULL
                    CONSTRAINT ad_slots_surface_valid
                    CHECK (surface IN ('home', 'servers', 'bots', 'category')),
    -- 12 is NSFW, which carries no ads.
    category        SMALLINT CHECK (category BETWEEN 1 AND 11),
    capacity        SMALLINT NOT NULL CHECK (capacity BETWEEN 1 AND 10),
    price_per_week  BIGINT NOT NULL CHECK (price_per_week > 0),
    active          BOOLEAN NOT NULL DEFAULT false,
    CONSTRAINT ad_slots_category_iff_surface CHECK ((surface = 'category') = (category IS NOT NULL))
);
COMMENT ON TABLE discordsh.ad_slots IS
    'A place ads are sold on: its surface, how many run at once, and credits per week.';

CREATE UNIQUE INDEX ad_slots_surface_category_uq
    ON discordsh.ad_slots (surface, COALESCE(category, 0));

CREATE TABLE discordsh.ad_bookings (
    booking_id    TEXT PRIMARY KEY DEFAULT public.gen_ulid(),
    slot_id       SMALLINT NOT NULL REFERENCES discordsh.ad_slots (slot_id),
    listing_id    TEXT NOT NULL REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    buyer_id      UUID NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    first_week    DATE NOT NULL,
    last_week     DATE NOT NULL,
    headline      TEXT NOT NULL CHECK (char_length(headline) BETWEEN 1 AND 60),
    blurb         TEXT NOT NULL CHECK (char_length(blurb) BETWEEN 1 AND 120),
    status        TEXT NOT NULL DEFAULT 'pending'
                  CONSTRAINT ad_bookings_status_valid
                  CHECK (status IN ('pending', 'approved', 'rejected', 'cancelled', 'taken_down')),
    credits_paid  BIGINT NOT NULL CHECK (credits_paid >= 0),
    reviewer_id   UUID REFERENCES auth.users (id) ON DELETE SET NULL,
    reviewed_at   TIMESTAMPTZ,
    reason        TEXT CHECK (char_length(reason) BETWEEN 1 AND 500),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at    TIMESTAMPTZ,
    CONSTRAINT ad_bookings_weeks_valid CHECK (
        extract(isodow FROM first_week) = 1
        AND extract(isodow FROM last_week) = 1
        AND last_week BETWEEN first_week AND first_week + 21
    ),
    UNIQUE (booking_id, slot_id)
);
COMMENT ON TABLE discordsh.ad_bookings IS
    'An ad bought for one of the buyer''s listings, one to four weeks on one slot, reviewed by staff before it runs.';

CREATE INDEX ad_bookings_slot_id_fkey_idx ON discordsh.ad_bookings (slot_id, first_week);
CREATE INDEX ad_bookings_listing_id_fkey_idx ON discordsh.ad_bookings (listing_id);
CREATE INDEX ad_bookings_buyer_id_fkey_idx ON discordsh.ad_bookings (buyer_id, created_at DESC);
CREATE INDEX ad_bookings_reviewer_id_fkey_idx ON discordsh.ad_bookings (reviewer_id);
CREATE INDEX ad_bookings_queue_idx ON discordsh.ad_bookings (first_week) WHERE status = 'pending';

CREATE TABLE discordsh.ad_booking_weeks (
    slot_id     SMALLINT NOT NULL,
    week        DATE NOT NULL CHECK (extract(isodow FROM week) = 1),
    place       SMALLINT NOT NULL CHECK (place >= 1),
    booking_id  TEXT NOT NULL,
    PRIMARY KEY (slot_id, week, place),
    UNIQUE (booking_id, week),
    FOREIGN KEY (booking_id, slot_id)
        REFERENCES discordsh.ad_bookings (booking_id, slot_id) ON DELETE CASCADE
);
COMMENT ON TABLE discordsh.ad_booking_weeks IS
    'The place a pending or approved booking holds in each of its weeks. A booking that stops holding them loses its rows.';

CREATE FUNCTION discordsh.trg_ad_booking_week_fits()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM discordsh.ad_bookings b
         WHERE b.booking_id = NEW.booking_id
           AND NEW.week BETWEEN b.first_week AND b.last_week
    ) THEN
        RAISE EXCEPTION 'week % is outside booking %', NEW.week, NEW.booking_id
            USING ERRCODE = '23514';
    END IF;
    IF NEW.place > (SELECT s.capacity FROM discordsh.ad_slots s WHERE s.slot_id = NEW.slot_id) THEN
        RAISE EXCEPTION 'slot % has no place %', NEW.slot_id, NEW.place
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER discordsh_ad_booking_week_fits
    BEFORE INSERT OR UPDATE ON discordsh.ad_booking_weeks
    FOR EACH ROW EXECUTE FUNCTION discordsh.trg_ad_booking_week_fits();

REVOKE ALL ON FUNCTION discordsh.trg_ad_booking_week_fits() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.trg_ad_booking_week_fits() TO service_role;
ALTER FUNCTION discordsh.trg_ad_booking_week_fits() OWNER TO service_role;

ALTER TABLE discordsh.ad_slots ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.ad_bookings ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.ad_booking_weeks ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON discordsh.ad_slots, discordsh.ad_bookings, discordsh.ad_booking_weeks
    FROM PUBLIC, anon, authenticated, service_role;
GRANT SELECT, INSERT, UPDATE, DELETE ON discordsh.ad_slots, discordsh.ad_bookings, discordsh.ad_booking_weeks
    TO service_role;

-- Starting prices from the plan; to be set from traffic before item 10 opens sales.
INSERT INTO discordsh.ad_slots (surface, category, capacity, price_per_week)
VALUES ('home', NULL, 3, 2000), ('servers', NULL, 1, 1000), ('bots', NULL, 1, 1000);
INSERT INTO discordsh.ad_slots (surface, category, capacity, price_per_week)
SELECT 'category', c, 1, 300 FROM generate_series(1, 11) AS c;

-- migrate:down

-- A booking was paid for in credits; refund and remove every one first.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM discordsh.ad_bookings) THEN
        RAISE EXCEPTION 'discord.sh ad bookings exist; refund and remove every one before rolling back';
    END IF;
END;
$$;

DROP TABLE IF EXISTS discordsh.ad_booking_weeks;
DROP FUNCTION IF EXISTS discordsh.trg_ad_booking_week_fits();
DROP TABLE IF EXISTS discordsh.ad_bookings;
DROP TABLE IF EXISTS discordsh.ad_slots;

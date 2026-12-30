//! How big built things are, from how big a body is.
//!
//! One tile is a metre, across or up, and everything a builder decides --
//! how tall a door is, how far apart two floors are, how high a railing --
//! follows from the bodies that walk through it. Those were measured off the
//! figures the game draws, not chosen: the tallest body is the head and hair
//! of a figure in its 48-pixel cell, 33 pixels from the ground row, which a
//! card standing toward the camera shows for a little under 1.7 tiles of
//! height; a hat or a pair of horns takes it to 1.9.
//!
//! A door sized by eye came out at 1.85 and a joist above it at 1.88, a hair
//! over a figure's head. Derived from this it cannot: the kit is rendered from
//! these numbers and the walk rule is built from them, so a change here is a
//! change everywhere, and the tests below hold the relations that matter.
//!
//! The terrain's own levels ([`crate::height::LEVEL_RISE`], two tiles) are a
//! landscape unit, not a storey: a tower stands its levels on them; a house
//! stands its storeys on these.

/// The tallest body, head and hair, in tiles.
pub const BODY: f32 = 1.7;

/// The tallest body with what can be worn on a head.
pub const BODY_WORN: f32 = 1.9;

/// Above the tallest worn body to the top of a door.
pub const HEADROOM: f32 = 0.3;

/// A door's clear opening: as tall as the tallest worn body and its headroom,
/// and wide enough for a body's shoulders with room either side.
pub const DOOR_HIGH: f32 = BODY_WORN + HEADROOM;
/// See [`DOOR_HIGH`].
pub const DOOR_WIDE: f32 = 0.9;

/// The beam over a door.
pub const LINTEL: f32 = 0.2;

/// How far a staff's banner hangs below the bar it is hung from.
pub const BANNER: f32 = 1.9;

/// A flag staff's bar: its banner's tail hangs at a door's height, so a
/// rider passes under it.
pub const FLAG_STAFF: f32 = DOOR_HIGH + BANNER;

/// A room's clear height, floor to the underside of the floor above: clear of
/// the lintel, so a joist never runs into a door frame.
pub const CEILING: f32 = 2.6;

/// The floor above a room, joists and boards.
pub const FLOOR: f32 = 0.4;

/// One storey, floor to floor. Whole, so every floor stands on the pixel grid.
pub const STOREY: f32 = CEILING + FLOOR;

/// A wall's thickness, centred on the tile edge it stands on.
pub const WALL: f32 = 0.25;

/// A railing, at the waist.
pub const RAIL: f32 = 1.0;

/// How far a stair climbs for each tile it runs: a storey in three tiles.
pub const STAIR_RISE: f32 = 1.0;

/// A table, a bench, a bed.
pub const TABLE: f32 = 0.75;
/// See [`TABLE`].
pub const BENCH: f32 = 0.45;
/// A table's top, across.
pub const TABLE_WIDE: f32 = 0.8;
/// See [`TABLE`].
pub const BED: f32 = 0.5;

/// A bed's length: the tallest body and its headroom, so a foot does not
/// hang off it.
pub const BED_LONG: f32 = BODY + HEADROOM;
/// A bed's width, for one.
pub const BED_WIDE: f32 = 0.9;

// How much floor a room needs, as clear floor between its walls' faces. A
// plan is drawn wall middle to wall middle, so a room loses a wall's
// thickness each way to them.

/// Clear floor a body walks along: its shoulders and the swing of its arms,
/// wider than a door so whoever comes through one is not walked into.
pub const WALKWAY: f32 = 1.0;
/// A corridor, where two pass each other.
pub const CORRIDOR: f32 = 1.2;
/// Floor in front of a piece to use it from -- pull a stool out, lift a
/// chest's lid -- and beside a bed to get into it.
pub const USE_CLEAR: f32 = 0.8;
/// Floor kept clear of furniture either side of a doorway.
pub const DOOR_CLEAR: f32 = 1.0;
/// A stair's foot and its head each open onto this much floor, so nobody
/// steps off a flight into a wall or a table.
pub const LANDING: f32 = 1.0;
/// Floor kept clear in front of a fire, of feet and of what burns.
pub const HEARTH_CLEAR: f32 = 1.0;

/// The smallest room a body lives in, a bedroom: a bed with room at its foot
/// one way, and the bed, room beside it and a door's clear floor the other,
/// with a chest or a second bed beside it -- four tiles square as drawn.
pub const ROOM_SHORT: f32 = 3.75;
/// See [`ROOM_SHORT`].
pub const ROOM_LONG: f32 = 3.75;

/// A living room or a common room: what a bedroom holds and a way through it,
/// and a table seated on both sides.
pub const LIVING_SHORT: f32 = 4.75;
/// See [`LIVING_SHORT`].
pub const LIVING_LONG: f32 = 5.75;

/// Tiles a curtain wall stands across, for the kit's wall pieces: the site
/// rule's `kbve_registry::site::WALL_THICK`, which a test holds it to.
pub const WALL_THICK: f32 = 4.0;

/// How far a gate arch's stone stands either side of its wall's line.
pub const ARCH_T: f32 = WALL / 2.0 + 0.05;

/// Half a three-tile gate arch's clear span; a great arch's is its run's half
/// less the pier this leaves at each end of a three-tile one.
pub const ARCH_SPAN: f32 = 1.3;

/// The lowest a great arch springs from: a wide one is round, from the crown
/// down its half span, and only a low one is flattened onto this.
pub const GREAT_SPRING: f32 = 1.8;

/// How far a great arch's crown stands under the top of the storeys it rises.
pub const CROWN_UNDER: f32 = 0.35;

/// How far a portcullis's iron teeth reach below its lowest rail.
pub const TEETH: f32 = 0.12;

// Held at build time rather than in a test: a sizing that breaks one of
// these does not build.
const _: () = assert!(
    DOOR_HIGH >= BODY_WORN + HEADROOM,
    "the tallest body clears a door"
);
const _: () = assert!(DOOR_WIDE > 0.5, "a body fits through a door");
const _: () = assert!(
    CEILING >= DOOR_HIGH + LINTEL,
    "a ceiling clears a door and its lintel"
);
const _: () = assert!(
    RAIL > BODY / 2.0 && RAIL < BODY * 0.7,
    "a railing comes to the waist"
);
const _: () = assert!(WALKWAY > DOOR_WIDE, "a walkway is wider than a door");
const _: () = assert!(CORRIDOR > WALKWAY, "two pass in a corridor");
const _: () = assert!(
    USE_CLEAR < WALKWAY,
    "a piece is used from less floor than is walked"
);
const _: () = assert!(
    DOOR_CLEAR >= WALKWAY && LANDING >= WALKWAY,
    "a door and a stair open onto a walkway"
);
const _: () = assert!(
    HEARTH_CLEAR >= USE_CLEAR,
    "a fire is kept clearer than a chest"
);
const _: () = assert!(
    ROOM_SHORT >= BED_LONG + USE_CLEAR,
    "a bed fits a room's short way with room at its foot"
);
const _: () = assert!(
    ROOM_LONG >= BED_WIDE + USE_CLEAR + DOOR_CLEAR && ROOM_LONG >= ROOM_SHORT,
    "a bed, room beside it and a door's clear floor fit a room's long way"
);
const _: () = assert!(
    LIVING_SHORT >= ROOM_SHORT + WALKWAY,
    "a living room holds a bedroom's floor and a way through"
);
const _: () = assert!(
    LIVING_SHORT >= TABLE_SEATED + WALKWAY,
    "a living room seats a table on both sides and leaves a way round"
);
const _: () = assert!(LIVING_LONG >= LIVING_SHORT);

/// A table with a body seated at it each side and room behind each to rise:
/// about a walkway's floor a side.
const TABLE_SEATED: f32 = TABLE_WIDE + 2.0 * WALKWAY;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_storey_is_whole_tiles_and_a_stair_ends_on_a_floor() {
        assert_eq!(STOREY, STOREY.round());
        assert_eq!((STOREY / STAIR_RISE).fract(), 0.0);
    }

    /// The kit draws a wall as thick as the site rule stands it.
    #[test]
    fn a_wall_is_drawn_as_thick_as_it_stands() {
        assert_eq!(WALL_THICK, kbve_registry::site::WALL_THICK as f32);
    }
}

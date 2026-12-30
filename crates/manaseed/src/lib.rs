//! The Mana Seed sprite systems, as much of them as is not the art.
//!
//! Two products by the same artist, drawn to one scale so their add-ons
//! interoperate, and both trialled here against `lpc`:
//!
//! * [`base`] -- the Character Base. Four drawn directions, animations split
//!   across 512x512 pages, and a weapon and an off-hand as paper-doll layers.
//!   This is the one the game draws.
//! * [`farmer`] -- the Farmer Sprite System. One 1024x1024 sheet per garment,
//!   sixteen layers, three drawn directions and the fourth mirrored. Retired
//!   in favour of the above, and kept for the reason its own note gives.
//!
//! Neither has an ingest and neither pulls in an image decoder. A sheet is a
//! plain rgba png on a fixed grid, so bevy's own loader reads one and a
//! texture atlas cuts it. Compare `lpc`, which needs a one-shot ingest over
//! thousands of json definitions before anything can be drawn at all.
//!
//! # Why this one
//!
//! Coverage. Every Mana Seed sheet occupies the same cells as every other, so
//! no animation can leave a character half-dressed. LPC's run reaches 100% of
//! heads and 35% of torsos, which is what forced the walk-borrowing fallback
//! and the lean offsets in the game's LPC rig. There is no fallback path on
//! this side because there is nothing to fall back from.

pub mod base;
pub mod farmer;

pub use base::layout::{Anim, CELL, COLUMNS, Facing, Page, ROWS};
pub use base::sheet::{Depth, SheetName};

/// Where a cell sits on a page, as a column and a row.
///
/// Cells are numbered row-major from the top-left, which is the order a bevy
/// texture atlas indexes its own grid -- so this exists to be read by a
/// person, not to convert anything.
pub fn cell_at(cell: u8) -> (u32, u32) {
    let cell = cell as u32;
    (cell % COLUMNS, cell / COLUMNS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_numbered_row_major() {
        assert_eq!(cell_at(0), (0, 0));
        assert_eq!(cell_at(7), (7, 0));
        assert_eq!(cell_at(8), (0, 1));
        assert_eq!(cell_at(63), (7, 7));
    }

    /// A page is square and holds 64 cells, which is why a cell index fits in
    /// a `u8` with room to spare.
    #[test]
    fn a_page_holds_sixty_four_cells() {
        assert_eq!(COLUMNS * ROWS, 64);
        assert_eq!(COLUMNS * CELL, 512);
        assert_eq!(ROWS * CELL, 512);
    }

    /// Both bases are drawn to one scale, which is what lets them share
    /// add-ons -- and what means the scale decision made for one holds for the
    /// other.
    #[test]
    fn both_bases_stand_the_same_height() {
        assert_eq!(base::layout::GROUND_ROW, farmer::layout::GROUND_ROW);
        assert!((base::layout::FIGURE_HEIGHT - farmer::layout::FIGURE_HEIGHT).abs() <= 1.0);
        assert_eq!(base::layout::CELL, farmer::layout::CELL);
    }
}

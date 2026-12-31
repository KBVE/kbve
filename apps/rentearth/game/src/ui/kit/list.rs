//! A list taller than its room: the rows that fit, from the first shown, a
//! wheel to move through them and a bar saying where it is.

use std::ops::Range;

use bevy::prelude::*;

use super::{CELL_EDGE, FAINT, block, put};

/// The bar's width at the list's right, and the gap left of it.
const BAR: f32 = 4.0;
const GAP: f32 = 6.0;
/// The shortest the bar's thumb is drawn.
const THUMB: f32 = 18.0;

/// `rows` rows each `high` laid one under another in `rect`, from `from`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct List {
    pub rect: Rect,
    pub high: f32,
    pub rows: usize,
    pub from: usize,
}

impl List {
    /// Kept from `from` only as far as there are rows past it to show.
    pub fn new(rect: Rect, high: f32, rows: usize, from: usize) -> Self {
        let mut list = Self {
            rect,
            high,
            rows,
            from,
        };
        list.from = from.min(list.last_from());
        list
    }

    /// How many rows fit.
    pub fn seen(&self) -> usize {
        (self.rect.height() / self.high.max(1.0)).floor() as usize
    }

    fn last_from(&self) -> usize {
        self.rows.saturating_sub(self.seen())
    }

    /// The rows shown.
    pub fn shown(&self) -> Range<usize> {
        self.from..(self.from + self.seen()).min(self.rows)
    }

    /// Whether some rows are not shown.
    pub fn overflows(&self) -> bool {
        self.rows > self.seen()
    }

    /// Where row `nth` is, if shown; short of the bar when there is one.
    pub fn row(&self, nth: usize) -> Option<Rect> {
        if !self.shown().contains(&nth) {
            return None;
        }
        let top = self.rect.min.y + self.high * (nth - self.from) as f32;
        let right = match self.overflows() {
            true => self.rect.max.x - BAR - GAP,
            false => self.rect.max.x,
        };
        Some(Rect::new(self.rect.min.x, top, right, top + self.high))
    }

    /// The row under `pointer`.
    pub fn at(&self, pointer: Vec2) -> Option<usize> {
        self.shown()
            .find(|nth| self.row(*nth).is_some_and(|row| row.contains(pointer)))
    }

    /// Moved a row by the wheel turned `delta` over it, up for more than
    /// none; whether it moved.
    pub fn wheel(&mut self, pointer: Option<Vec2>, delta: f32) -> bool {
        let over = pointer.is_some_and(|at| self.rect.contains(at));
        if !over || delta == 0.0 {
            return false;
        }
        let was = self.from;
        self.from = match delta > 0.0 {
            true => self.from.saturating_sub(1),
            false => (self.from + 1).min(self.last_from()),
        };
        self.from != was
    }

    /// The bar's thumb, sized to how much is shown and placed by how far down.
    pub fn thumb(&self) -> Option<Rect> {
        if !self.overflows() {
            return None;
        }
        let track = self.rect.height();
        let long = (track * self.seen() as f32 / self.rows as f32).max(THUMB);
        let down = self.from as f32 / self.last_from().max(1) as f32;
        let top = self.rect.min.y + (track - long) * down;
        let left = self.rect.max.x - BAR;
        Some(Rect::new(left, top, self.rect.max.x, top + long))
    }
}

/// The list's bar, if it overflows: a faint track and its thumb.
pub fn list_bar(commands: &mut Commands, root: Entity, list: &List) {
    let Some(thumb) = list.thumb() else {
        return;
    };
    let r = list.rect;
    let track = block(r.max.x - BAR, r.min.y, BAR, r.height());
    put(commands, root, (track, BackgroundColor(CELL_EDGE)), None);
    let node = block(thumb.min.x, thumb.min.y, thumb.width(), thumb.height());
    put(commands, root, (node, BackgroundColor(FAINT)), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(rows: usize, from: usize) -> List {
        List::new(Rect::new(0.0, 0.0, 300.0, 200.0), 40.0, rows, from)
    }

    #[test]
    fn a_short_list_shows_every_row_full_width_and_no_bar() {
        let list = of(3, 2);
        assert_eq!(list.from, 0, "nothing to scroll past");
        assert_eq!(list.shown(), 0..3);
        assert_eq!(list.row(2), Some(Rect::new(0.0, 80.0, 300.0, 120.0)));
        assert_eq!(list.thumb(), None);
    }

    #[test]
    fn a_long_list_shows_what_fits_from_where_it_was_left() {
        let list = of(12, 4);
        assert_eq!(list.seen(), 5);
        assert_eq!(list.shown(), 4..9);
        assert_eq!(list.row(3), None);
        assert_eq!(list.row(4).unwrap().min.y, 0.0);
        assert!(list.row(4).unwrap().max.x < 300.0, "short of the bar");
        assert_eq!(of(12, 50).from, 7, "never past the last page");
    }

    #[test]
    fn the_wheel_moves_a_row_only_over_the_list_and_stops_at_its_ends() {
        let mut list = of(7, 0);
        let over = Some(Vec2::new(10.0, 10.0));
        assert!(!list.wheel(Some(Vec2::new(400.0, 10.0)), -1.0));
        assert!(!list.wheel(over, 1.0), "already at the top");
        assert!(list.wheel(over, -1.0));
        assert!(list.wheel(over, -1.0));
        assert!(!list.wheel(over, -1.0), "at the bottom");
        assert_eq!(list.shown(), 2..7);
        assert_eq!(list.at(Vec2::new(10.0, 45.0)), Some(3));
        assert_eq!(list.at(Vec2::new(298.0, 45.0)), None, "on the bar");
    }

    #[test]
    fn the_thumb_runs_the_track_from_top_to_bottom() {
        let top = of(20, 0).thumb().unwrap();
        let bottom = of(20, 15).thumb().unwrap();
        assert_eq!(top.min.y, 0.0);
        assert_eq!(top.height(), 50.0, "a quarter shown");
        assert_eq!(bottom.max.y, 200.0);
        assert_eq!(of(400, 0).thumb().unwrap().height(), THUMB);
    }
}
